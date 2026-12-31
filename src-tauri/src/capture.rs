use crate::window::{client_to_screen, get_window_rect, validate_locked_window, WindowInfo};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{resize, FilterType};
use image::{ColorType, RgbImage};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS, PW_CLIENTONLY};

/// Max width of the unified logical/output snapshot image (DESIGN.md Section 3.2).
/// Windows <= 540px wide are kept 1:1; wider windows are scaled down proportionally
/// while preserving exact scale factor for 1:1 OCR & click coordinate mapping.
pub const MAX_SNAPSHOT_WIDTH: u32 = 540;
const PW_RENDERFULLCONTENT_BIT: u32 = 0x0000_0002;
const JPEG_QUALITY: u8 = 88;

pub struct RawCapture {
    pub window: WindowInfo,
    /// Top-down BGRA32 physical client pixels (alpha normalized to 255)
    pub raw_bgra: Vec<u8>,
    pub phys_width: u32,
    pub phys_height: u32,
    pub img_width: u32,
    pub img_height: u32,
    pub scale: f64,
    pub image_base64: String,
    pub mime_type: String,
    pub capture_method: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScreenDiff {
    /// "none" | "partial" | "major"
    pub change_level: &'static str,
    pub change_percent: f64,
    /// Subset of ["top", "middle", "bottom"] that changed >= 0.5%
    pub changed_regions: Vec<&'static str>,
}

/// Compare two top-down BGRA32 frames of the same window using 3 vertical bands
/// (top / middle / bottom) so localized scrolling ad banners only report `partial`
/// in a single band rather than falsely claiming a full page jump.
pub fn compute_screen_diff(
    before: &[u8],
    after: &[u8],
    width: u32,
    height: u32,
) -> ScreenDiff {
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || before.len() < expected || after.len() < expected {
        return ScreenDiff {
            change_level: "major",
            change_percent: 100.0,
            changed_regions: vec!["top", "middle", "bottom"],
        };
    }

    let h = height as usize;
    let w = width as usize;
    let b1 = h / 3;
    let b2 = (h * 2) / 3;

    let mut band_total = [0u64; 3];
    let mut band_changed = [0u64; 3];
    let step = 2usize; // sample 25% of pixels for <2ms latency

    let mut y = 0;
    while y < h {
        let band = if y < b1 {
            0
        } else if y < b2 {
            1
        } else {
            2
        };
        let row_off = y * w * 4;
        let mut x = 0;
        while x < w {
            let idx = row_off + x * 4;
            let dr = (before[idx + 2] as i16 - after[idx + 2] as i16).abs();
            let dg = (before[idx + 1] as i16 - after[idx + 1] as i16).abs();
            let db = (before[idx] as i16 - after[idx] as i16).abs();
            band_total[band] += 1;
            if dr + dg + db > 36 {
                band_changed[band] += 1;
            }
            x += step;
        }
        y += step;
    }

    let total_px: u64 = band_total.iter().sum();
    let changed_px: u64 = band_changed.iter().sum();
    let raw_pct = if total_px > 0 {
        (changed_px as f64 / total_px as f64) * 100.0
    } else {
        0.0
    };
    let change_percent = (raw_pct * 10.0).round() / 10.0;

    let names = ["top", "middle", "bottom"];
    let mut changed_regions = Vec::new();
    for i in 0..3 {
        if band_total[i] > 0 {
            let band_pct = (band_changed[i] as f64 / band_total[i] as f64) * 100.0;
            if band_pct >= 0.5 {
                changed_regions.push(names[i]);
            }
        }
    }

    let change_level = if change_percent < 0.2 && changed_regions.is_empty() {
        "none"
    } else if change_percent >= 12.0 && changed_regions.len() >= 2 {
        "major"
    } else {
        "partial"
    };

    ScreenDiff {
        change_level,
        change_percent,
        changed_regions,
    }
}

/// Lightweight BGRA-only capture (skips JPEG encoding & OCR) for fast before/after click diffing.
pub fn capture_raw_bgra_only(hwnd_raw: isize) -> Result<(Vec<u8>, u32, u32), String> {
    let win = validate_locked_window(hwnd_raw)?;
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let (raw_bgra, _) = capture_with_fallback(hwnd, hwnd_raw, &win)?;
    Ok((raw_bgra, win.client_width as u32, win.client_height as u32))
}

/// Compute unified output image dimensions and scale factor from physical client pixels.
pub fn compute_unified_dims(phys_w: u32, phys_h: u32) -> (u32, u32, f64) {
    if phys_w <= MAX_SNAPSHOT_WIDTH || phys_w == 0 {
        (phys_w, phys_h, 1.0)
    } else {
        let scale = MAX_SNAPSHOT_WIDTH as f64 / phys_w as f64;
        let img_h = ((phys_h as f64 * scale).round() as u32).max(1);
        (MAX_SNAPSHOT_WIDTH, img_h, scale)
    }
}

/// Convert unified snapshot image coordinates -> physical client coordinates with hard bounds check.
pub fn image_to_client_phys(
    img_x: f64,
    img_y: f64,
    img_w: u32,
    img_h: u32,
    phys_w: u32,
    phys_h: u32,
    scale: f64,
) -> Result<(i32, i32), String> {
    if !img_x.is_finite() || !img_y.is_finite() {
        return Err("坐标值非法（非有限数字）".to_string());
    }
    if img_x < 0.0 || img_y < 0.0 || img_x >= img_w as f64 || img_y >= img_h as f64 {
        return Err(format!(
            "目标坐标 ({img_x:.1}, {img_y:.1}) 超出锁定窗口合法边界 [0..{img_w}, 0..{img_h}]，已拦截"
        ));
    }
    let effective_scale = if scale > 0.0 { scale } else { 1.0 };
    let px = (img_x / effective_scale)
        .round()
        .clamp(0.0, (phys_w.saturating_sub(1)) as f64) as i32;
    let py = (img_y / effective_scale)
        .round()
        .clamp(0.0, (phys_h.saturating_sub(1)) as f64) as i32;
    Ok((px, py))
}

/// Capture the locked window's client area in pure memory.
/// Tries PrintWindow(PW_CLIENTONLY | PW_RENDERFULLCONTENT), then PrintWindow(PW_RENDERFULLCONTENT)
/// cropped to client rect, then BitBlt from client DC.
pub fn capture_window_client(hwnd_raw: isize, encode_image: bool) -> Result<RawCapture, String> {
    let win = validate_locked_window(hwnd_raw)?;
    let cli_w = win.client_width as u32;
    let cli_h = win.client_height as u32;
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);

    let (raw_bgra, capture_method) = capture_with_fallback(hwnd, hwnd_raw, &win)?;
    let (img_width, img_height, scale) = compute_unified_dims(cli_w, cli_h);

    let (image_base64, mime_type) = if encode_image {
        let jpeg_bytes = encode_bgra_to_jpeg(&raw_bgra, cli_w, cli_h, img_width, img_height)?;
        (BASE64.encode(&jpeg_bytes), "image/jpeg".to_string())
    } else {
        (String::new(), "image/jpeg".to_string())
    };

    Ok(RawCapture {
        window: win,
        raw_bgra,
        phys_width: cli_w,
        phys_height: cli_h,
        img_width,
        img_height,
        scale,
        image_base64,
        mime_type,
        capture_method,
    })
}

fn capture_with_fallback(
    hwnd: HWND,
    hwnd_raw: isize,
    win: &WindowInfo,
) -> Result<(Vec<u8>, String), String> {
    let cli_w = win.client_width;
    let cli_h = win.client_height;

    // 1. Primary: PrintWindow(PW_CLIENTONLY | PW_RENDERFULLCONTENT)
    let primary = capture_print_window_dib(
        hwnd,
        cli_w,
        cli_h,
        PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT_BIT),
    );
    if let Ok(ref buf) = primary {
        if has_non_black_pixels(buf, cli_w as u32, cli_h as u32) {
            return Ok((buf.clone(), "PrintWindow(Client+FullContent)".to_string()));
        }
    }

    // 2. Fallback A: PrintWindow(PW_RENDERFULLCONTENT) full window then crop to client rect
    if let Ok(buf) = capture_print_window_cropped(hwnd, hwnd_raw, win) {
        if has_non_black_pixels(&buf, cli_w as u32, cli_h as u32) {
            return Ok((buf, "PrintWindow(FullContent+Crop)".to_string()));
        }
    }

    // 3. Fallback B: BitBlt from client DC
    if let Ok(buf) = capture_bitblt_client(hwnd, cli_w, cli_h) {
        if has_non_black_pixels(&buf, cli_w as u32, cli_h as u32) {
            return Ok((buf, "BitBlt(ClientDC)".to_string()));
        }
    }

    // If the window genuinely rendered an all-black frame, still return primary PrintWindow buffer
    if let Ok(buf) = primary {
        return Ok((buf, "PrintWindow(Client+FullContent/Dark)".to_string()));
    }

    Err("截屏失败：PrintWindow 与 BitBlt 均未能捕获窗口画面".to_string())
}

fn capture_print_window_dib(
    hwnd: HWND,
    width: i32,
    height: i32,
    flags: PRINT_WINDOW_FLAGS,
) -> Result<Vec<u8>, String> {
    if width <= 0 || height <= 0 {
        return Err("无效的截屏尺寸".to_string());
    }
    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC 失败".to_string());
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                return Err(format!("CreateDIBSection 失败: {e}"));
            }
        };

        let old = SelectObject(mem_dc, hbmp.into());
        let ok = PrintWindow(hwnd, mem_dc, flags).as_bool();

        let total = (width as usize) * (height as usize) * 4;
        let mut out = if ok && !bits.is_null() {
            std::slice::from_raw_parts(bits as *const u8, total).to_vec()
        } else {
            Vec::new()
        };

        SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);

        if !ok || out.is_empty() {
            return Err("PrintWindow 返回失败".to_string());
        }

        // Normalize alpha channel to 255 (GDI leaves alpha=0 on many surfaces)
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(out)
    }
}

fn capture_print_window_cropped(
    hwnd: HWND,
    hwnd_raw: isize,
    win: &WindowInfo,
) -> Result<Vec<u8>, String> {
    let wr = get_window_rect(hwnd_raw)?;
    let (cli_screen_x, cli_screen_y) = client_to_screen(hwnd_raw, 0, 0)?;
    let full_w = wr.right - wr.left;
    let full_h = wr.bottom - wr.top;
    let full = capture_print_window_dib(
        hwnd,
        full_w,
        full_h,
        PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT_BIT),
    )?;

    let off_x = (cli_screen_x - wr.left).max(0) as usize;
    let off_y = (cli_screen_y - wr.top).max(0) as usize;
    let cli_w = win.client_width as usize;
    let cli_h = win.client_height as usize;
    let full_w_u = full_w as usize;
    let full_h_u = full_h as usize;

    let mut cropped = vec![0u8; cli_w * cli_h * 4];
    for y in 0..cli_h {
        let src_y = off_y + y;
        if src_y >= full_h_u {
            break;
        }
        let copy_w = cli_w.min(full_w_u.saturating_sub(off_x));
        let src_start = (src_y * full_w_u + off_x) * 4;
        let dst_start = y * cli_w * 4;
        cropped[dst_start..dst_start + copy_w * 4]
            .copy_from_slice(&full[src_start..src_start + copy_w * 4]);
    }
    Ok(cropped)
}

fn capture_bitblt_client(hwnd: HWND, width: i32, height: i32) -> Result<Vec<u8>, String> {
    if width <= 0 || height <= 0 {
        return Err("无效的 BitBlt 尺寸".to_string());
    }
    unsafe {
        let src_dc = GetDC(Some(hwnd));
        if src_dc.is_invalid() {
            return Err("GetDC 失败".to_string());
        }
        let mem_dc = CreateCompatibleDC(Some(src_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(Some(hwnd), src_dc);
            return Err("CreateCompatibleDC 失败".to_string());
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(e) => {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(Some(hwnd), src_dc);
                return Err(format!("CreateDIBSection 失败: {e}"));
            }
        };

        let old = SelectObject(mem_dc, hbmp.into());
        let ok = BitBlt(mem_dc, 0, 0, width, height, Some(src_dc), 0, 0, SRCCOPY).is_ok();

        let total = (width as usize) * (height as usize) * 4;
        let mut out = if ok && !bits.is_null() {
            std::slice::from_raw_parts(bits as *const u8, total).to_vec()
        } else {
            Vec::new()
        };

        SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(Some(hwnd), src_dc);

        if !ok || out.is_empty() {
            return Err("BitBlt 捕获失败".to_string());
        }
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(out)
    }
}

fn has_non_black_pixels(bgra: &[u8], width: u32, height: u32) -> bool {
    if width == 0 || height == 0 || bgra.len() < (width as usize * height as usize * 4) {
        return false;
    }
    let step_x = (width / 16).max(1);
    let step_y = (height / 16).max(1);
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let idx = ((y * width + x) * 4) as usize;
            if bgra[idx] > 4 || bgra[idx + 1] > 4 || bgra[idx + 2] > 4 {
                return true;
            }
            x += step_x;
        }
        y += step_y;
    }
    false
}

fn encode_bgra_to_jpeg(
    bgra: &[u8],
    phys_w: u32,
    phys_h: u32,
    out_w: u32,
    out_h: u32,
) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity((phys_w as usize) * (phys_h as usize) * 3);
    for px in bgra.chunks_exact(4) {
        rgb.push(px[2]); // R
        rgb.push(px[1]); // G
        rgb.push(px[0]); // B
    }
    let img = RgbImage::from_raw(phys_w, phys_h, rgb)
        .ok_or_else(|| "构造 RGB 图像缓冲失败".to_string())?;

    let final_img = if out_w != phys_w || out_h != phys_h {
        resize(&img, out_w, out_h, FilterType::Lanczos3)
    } else {
        img
    };

    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    encoder
        .encode(
            final_img.as_raw(),
            final_img.width(),
            final_img.height(),
            ColorType::Rgb8.into(),
        )
        .map_err(|e| format!("JPEG 编码失败: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_dims_keeps_narrow_1_to_1_and_scales_wide() {
        assert_eq!(compute_unified_dims(414, 780), (414, 780, 1.0));
        assert_eq!(compute_unified_dims(540, 960), (540, 960, 1.0));
        let (w, h, s) = compute_unified_dims(1080, 1920);
        assert_eq!(w, 540);
        assert_eq!(h, 960);
        assert!((s - 0.5).abs() < 1e-6);
    }

    #[test]
    fn coordinate_conversion_enforces_hard_bounds() {
        assert_eq!(
            image_to_client_phys(270.0, 480.0, 540, 960, 1080, 1920, 0.5).unwrap(),
            (540, 960)
        );
        assert!(image_to_client_phys(-1.0, 10.0, 414, 780, 414, 780, 1.0).is_err());
        assert!(image_to_client_phys(414.0, 10.0, 414, 780, 414, 780, 1.0).is_err());
        assert!(image_to_client_phys(10.0, 780.0, 414, 780, 414, 780, 1.0).is_err());
        assert!(image_to_client_phys(f64::NAN, 10.0, 414, 780, 414, 780, 1.0).is_err());
    }

    #[test]
    fn non_black_detector_works() {
        let black = vec![0u8; 32 * 32 * 4];
        assert!(!has_non_black_pixels(&black, 32, 32));
        let mut lit = black;
        lit[2] = 200;
        assert!(has_non_black_pixels(&lit, 32, 32));
    }

    #[test]
    fn spatial_diff_distinguishes_dead_click_top_banner_and_page_jump() {
        let w = 60u32;
        let h = 90u32;
        let base = vec![240u8; (w * h * 4) as usize];

        // 1. Identical frames -> none
        let d_none = compute_screen_diff(&base, &base, w, h);
        assert_eq!(d_none.change_level, "none");
        assert!(d_none.changed_regions.is_empty());

        // 2. Only top ad banner changes (rows 0..25) -> partial in ["top"] only
        let mut banner = base.clone();
        for y in 0..25usize {
            for x in 0..w as usize {
                let idx = (y * w as usize + x) * 4;
                banner[idx] = 20;
                banner[idx + 1] = 100;
                banner[idx + 2] = 220;
            }
        }
        let d_banner = compute_screen_diff(&base, &banner, w, h);
        assert_eq!(d_banner.change_level, "partial");
        assert_eq!(d_banner.changed_regions, vec!["top"]);

        // 3. Full page navigation -> major across multiple bands
        let jumped = vec![30u8; (w * h * 4) as usize];
        let d_major = compute_screen_diff(&base, &jumped, w, h);
        assert_eq!(d_major.change_level, "major");
        assert_eq!(d_major.changed_regions, vec!["top", "middle", "bottom"]);
    }
}
