use crate::state::{OcrItem, WordSpan};
use image::imageops::{resize, FilterType};
use image::RgbaImage;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

pub struct OcrRunResult {
    pub language: String,
    pub warning: Option<String>,
    pub items: Vec<OcrItem>,
}

#[derive(Debug, Clone)]
struct RawWord {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Run Windows native WinRT OCR purely in memory on top-down BGRA32 physical pixels.
/// Output bounding boxes and centers are mapped directly into the unified snapshot image space.
pub fn run_ocr_on_bgra(
    bgra: &[u8],
    phys_w: u32,
    phys_h: u32,
    img_w: u32,
    img_h: u32,
    snapshot_scale: f64,
) -> Result<OcrRunResult, String> {
    if phys_w == 0 || phys_h == 0 {
        return Err("OCR 输入图像尺寸无效".to_string());
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let (engine, language, warning) = create_ocr_engine()?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(4096);

    // Phase 0 empirically validated: 2x bicubic upscaling on narrow/96-DPI captures (< 800px)
    // significantly improves Chinese small-font recognition recall with minimal latency (~20ms).
    let (ocr_buf, ocr_w, ocr_h, ocr_upscale) =
        if phys_w < 800 && phys_w * 2 <= max_dim && phys_h * 2 <= max_dim {
            let up = upscale_bgra_2x(bgra, phys_w, phys_h)?;
            (up, phys_w * 2, phys_h * 2, 2.0f64)
        } else if phys_w > max_dim || phys_h > max_dim {
            let ratio = (max_dim as f64 / phys_w.max(phys_h) as f64).min(1.0);
            let nw = ((phys_w as f64 * ratio).floor() as u32).max(1);
            let nh = ((phys_h as f64 * ratio).floor() as u32).max(1);
            let scaled = resize_bgra(bgra, phys_w, phys_h, nw, nh)?;
            (scaled, nw, nh, nw as f64 / phys_w as f64)
        } else {
            (bgra.to_vec(), phys_w, phys_h, 1.0f64)
        };

    let buffer = CryptographicBuffer::CreateFromByteArray(&ocr_buf)
        .map_err(|e| format!("创建 WinRT 图像缓冲失败: {e}"))?;
    let soft_bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        ocr_w as i32,
        ocr_h as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("构造 SoftwareBitmap 失败: {e}"))?;

    let result = engine
        .RecognizeAsync(&soft_bmp)
        .map_err(|e| format!("启动 WinRT OCR 失败: {e}"))?
        .join()
        .map_err(|e| format!("等待 WinRT OCR 结果失败: {e}"))?;

    let lines = result
        .Lines()
        .map_err(|e| format!("读取 OCR 文本行失败: {e}"))?;

    // Factor converting OCR pixel coordinates -> unified snapshot image coordinates
    let coord_factor = snapshot_scale / ocr_upscale;
    let mut items: Vec<OcrItem> = Vec::new();
    let mut next_id = 1usize;

    for i in 0..lines.Size().unwrap_or(0) {
        let Ok(line) = lines.GetAt(i) else { continue };
        let Ok(words_col) = line.Words() else { continue };
        let count = words_col.Size().unwrap_or(0);
        if count == 0 {
            continue;
        }

        let mut raw_words = Vec::with_capacity(count as usize);
        for j in 0..count {
            let Ok(w) = words_col.GetAt(j) else { continue };
            let Ok(text) = w.Text() else { continue };
            let Ok(rect) = w.BoundingRect() else { continue };
            raw_words.push(RawWord {
                text: text.to_string(),
                x: rect.X,
                y: rect.Y,
                w: rect.Width,
                h: rect.Height,
            });
        }

        let segments = split_and_normalize_line(&raw_words, coord_factor, img_w, img_h);
        for mut seg in segments {
            if seg.text.trim().is_empty() {
                continue;
            }
            seg.id = next_id;
            next_id += 1;
            items.push(seg);
        }
    }

    // Sort top-to-bottom (with minor Y tolerance), then left-to-right
    items.sort_by(|a, b| {
        let row_a = a.y / 12;
        let row_b = b.y / 12;
        row_a.cmp(&row_b).then_with(|| a.x.cmp(&b.x))
    });
    for (idx, item) in items.iter_mut().enumerate() {
        item.id = idx + 1;
    }

    Ok(OcrRunResult {
        language,
        warning,
        items,
    })
}

fn create_ocr_engine() -> Result<(OcrEngine, String, Option<String>), String> {
    let zh = Language::CreateLanguage(&HSTRING::from("zh-Hans"))
        .map_err(|e| format!("初始化 zh-Hans 语言对象失败: {e}"))?;

    if OcrEngine::IsLanguageSupported(&zh).unwrap_or(false) {
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&zh) {
            let tag = engine
                .RecognizerLanguage()
                .and_then(|l| l.LanguageTag())
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "zh-Hans".to_string());
            return Ok((engine, tag, None));
        }
    }

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
        format!("未能初始化 Windows OCR 引擎（本机可能未安装任何 OCR 语言包）: {e}")
    })?;
    let tag = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "default".to_string());

    let warning = if !tag.to_ascii_lowercase().starts_with("zh") {
        Some(format!(
            "未检测到简体中文 (zh-Hans) OCR 语言包，已回退使用 {tag}，中文识别准确率可能下降"
        ))
    } else {
        None
    };

    Ok((engine, tag, warning))
}

fn upscale_bgra_2x(bgra: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    resize_bgra(bgra, w, h, w * 2, h * 2)
}

fn resize_bgra(bgra: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Result<Vec<u8>, String> {
    // RgbaImage treats 4 channels identically during CatmullRom resampling, so BGRA in -> BGRA out!
    let img = RgbaImage::from_raw(src_w, src_h, bgra.to_vec())
        .ok_or_else(|| "OCR 缩放缓冲构造失败".to_string())?;
    let resized = resize(&img, dst_w, dst_h, FilterType::CatmullRom);
    Ok(resized.into_raw())
}

/// Split a single WinRT OCR line into independent UI segments if there is a wide horizontal gap
/// (e.g., two side-by-side buttons or bottom tab items), and normalize CJK inter-character spaces.
fn split_and_normalize_line(
    words: &[RawWord],
    coord_factor: f64,
    img_w: u32,
    img_h: u32,
) -> Vec<OcrItem> {
    if words.is_empty() {
        return Vec::new();
    }

    let mut sorted = words.to_vec();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));

    let avg_h = sorted.iter().map(|w| w.h).sum::<f32>() / sorted.len() as f32;
    let gap_threshold = (avg_h * 1.8).max(24.0);

    let mut groups: Vec<Vec<RawWord>> = Vec::new();
    let mut current: Vec<RawWord> = vec![sorted[0].clone()];

    for w in sorted.into_iter().skip(1) {
        let prev = current.last().unwrap();
        let gap = w.x - (prev.x + prev.w);
        if gap > gap_threshold {
            groups.push(current);
            current = vec![w];
        } else {
            current.push(w);
        }
    }
    groups.push(current);

    let max_x_bound = img_w.saturating_sub(1) as i32;
    let max_y_bound = img_h.saturating_sub(1) as i32;

    groups
        .into_iter()
        .map(|grp| {
            let mut text = String::new();
            let mut word_spans = Vec::with_capacity(grp.len());
            let mut min_x = f32::MAX;
            let mut min_y = f32::MAX;
            let mut max_x = 0.0f32;
            let mut max_y = 0.0f32;

            for w in &grp {
                if !text.is_empty() && should_insert_space(&text, &w.text) {
                    text.push(' ');
                }
                let char_start = text.chars().count();
                text.push_str(&w.text);
                let char_end = text.chars().count();

                let wx = ((w.x as f64) * coord_factor).round() as i32;
                let wy = ((w.y as f64) * coord_factor).round() as i32;
                let ww = ((w.w as f64) * coord_factor).round().max(1.0) as i32;
                let wh = ((w.h as f64) * coord_factor).round().max(1.0) as i32;
                word_spans.push(WordSpan {
                    char_start,
                    char_end,
                    bbox: [wx.clamp(0, max_x_bound), wy.clamp(0, max_y_bound), ww, wh],
                });

                min_x = min_x.min(w.x);
                min_y = min_y.min(w.y);
                max_x = max_x.max(w.x + w.w);
                max_y = max_y.max(w.y + w.h);
            }

            let bx = ((min_x as f64) * coord_factor).round() as i32;
            let by = ((min_y as f64) * coord_factor).round() as i32;
            let bw = (((max_x - min_x) as f64) * coord_factor).round().max(1.0) as i32;
            let bh = (((max_y - min_y) as f64) * coord_factor).round().max(1.0) as i32;

            let cx = (bx + bw / 2).clamp(0, max_x_bound);
            let cy = (by + bh / 2).clamp(0, max_y_bound);
            let norm_x = if img_w > 0 {
                ((cx as f64 / img_w as f64) * 1000.0).round() as i32
            } else {
                0
            };
            let norm_y = if img_h > 0 {
                ((cy as f64 / img_h as f64) * 1000.0).round() as i32
            } else {
                0
            };

            OcrItem {
                id: 0,
                text,
                x: cx,
                y: cy,
                bbox: [bx.clamp(0, max_x_bound), by.clamp(0, max_y_bound), bw, bh],
                norm: [norm_x, norm_y],
                word_spans,
            }
        })
        .collect()
}

fn should_insert_space(prev: &str, next: &str) -> bool {
    let Some(last) = prev.chars().last() else {
        return false;
    };
    let Some(first) = next.chars().next() else {
        return false;
    };
    last.is_ascii_alphanumeric() && first.is_ascii_alphanumeric()
}

pub fn normalize_query(s: &str) -> String {
    let trimmed = s.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            prev_space = true;
            continue;
        }
        if prev_space && !out.is_empty() {
            let last = out.chars().last().unwrap();
            if last.is_ascii_alphanumeric() && ch.is_ascii_alphanumeric() {
                out.push(' ');
            }
        }
        prev_space = false;
        out.extend(ch.to_lowercase());
    }
    out
}

#[derive(Debug, Clone)]
pub struct MatchedTarget {
    pub x: i32,
    pub y: i32,
    pub matched_text: String,
    pub match_type: &'static str,
}

/// Find clickable target coordinates by OCR text.
/// Priority:
/// 1. Exact match (case-insensitive, normalized)
/// 2. Substring match (computes center strictly from matched word spans)
/// 3. Conservative sliding-window fuzzy fallback (only for queries >= 3 chars,
///    tolerating 1 typo for 3-5 char labels such as "欠费补缴" vs "欠些补缴" / "优惠券" vs "优恿券")
pub fn find_ocr_target(
    items: &[OcrItem],
    query: &str,
    occurrence: usize,
) -> Result<MatchedTarget, String> {
    let norm_q = normalize_query(query);
    if norm_q.is_empty() {
        return Err("text 匹配关键词不能为空".to_string());
    }
    let occ = occurrence.max(1);

    let mut exact_hits: Vec<MatchedTarget> = Vec::new();
    let mut partial_hits: Vec<MatchedTarget> = Vec::new();

    for item in items {
        let norm_text = normalize_query(&item.text);
        if norm_text == norm_q {
            exact_hits.push(MatchedTarget {
                x: item.x,
                y: item.y,
                matched_text: item.text.clone(),
                match_type: "exact",
            });
        } else if let Some(char_pos) = find_char_substring(&item.text.to_lowercase(), &norm_q) {
            let q_len = norm_q.chars().count();
            let (tx, ty) = subrange_center(item, char_pos, char_pos + q_len);
            partial_hits.push(MatchedTarget {
                x: tx,
                y: ty,
                matched_text: item.text.clone(),
                match_type: "substring",
            });
        } else if norm_text.contains(&norm_q) {
            partial_hits.push(MatchedTarget {
                x: item.x,
                y: item.y,
                matched_text: item.text.clone(),
                match_type: "substring",
            });
        }
    }

    let pool: Vec<MatchedTarget> = if !exact_hits.is_empty() {
        exact_hits
    } else if !partial_hits.is_empty() {
        partial_hits
    } else {
        find_fuzzy_matches(items, &norm_q)
    };

    if pool.is_empty() {
        let preview: Vec<String> = items.iter().take(12).map(|i| i.text.clone()).collect();
        return Err(format!(
            "OCR 未找到包含 \"{query}\" 的文字。当前页面识别到的文字（前 12 项）: {}",
            if preview.is_empty() {
                "(无)".to_string()
            } else {
                preview.join(" | ")
            }
        ));
    }

    pool.get(occ - 1).cloned().ok_or_else(|| {
        format!(
            "匹配 \"{query}\" 共命中 {} 项，请求的 occurrence={occ} 超出范围",
            pool.len()
        )
    })
}

fn find_fuzzy_matches(items: &[OcrItem], norm_q: &str) -> Vec<MatchedTarget> {
    let q_chars: Vec<char> = norm_q.chars().collect();
    let q_len = q_chars.len();
    // Never fuzzy-match 1-2 char labels (too risky for short UI buttons like "首页" / "我的")
    if q_len < 3 {
        return Vec::new();
    }
    let max_edits = if q_len <= 5 {
        1usize
    } else if q_len <= 9 {
        2usize
    } else {
        q_len / 4
    };

    let mut scored: Vec<(usize, usize, MatchedTarget)> = Vec::new();

    for (idx, item) in items.iter().enumerate() {
        let item_lower = item.text.to_lowercase();
        let t_chars: Vec<char> = item_lower.chars().collect();
        let t_len = t_chars.len();
        if t_len + max_edits < q_len {
            continue;
        }

        let mut best_dist = usize::MAX;
        let mut best_span: (usize, usize) = (0, t_len);

        if t_len <= q_len {
            let d = levenshtein_chars(&q_chars, &t_chars);
            if d < best_dist {
                best_dist = d;
                best_span = (0, t_len);
            }
        } else {
            // Slide windows of size q_len (and q_len - 1 / q_len + 1 when valid) to tolerate
            // leading icon artifacts (e.g. "O站内清息" matching "站内消息") and minor length drift.
            let min_w = q_len.saturating_sub(1).max(2);
            let max_w = (q_len + 1).min(t_len);
            for win_len in min_w..=max_w {
                for start in 0..=(t_len - win_len) {
                    let d = levenshtein_chars(&q_chars, &t_chars[start..start + win_len]);
                    if d < best_dist {
                        best_dist = d;
                        best_span = (start, start + win_len);
                    }
                }
            }
        }

        if best_dist <= max_edits {
            let (tx, ty) = subrange_center(item, best_span.0, best_span.1);
            scored.push((
                best_dist,
                idx,
                MatchedTarget {
                    x: tx,
                    y: ty,
                    matched_text: item.text.clone(),
                    match_type: "fuzzy",
                },
            ));
        }
    }

    scored.sort_by_key(|(dist, idx, _)| (*dist, *idx));
    scored.into_iter().map(|(_, _, m)| m).collect()
}

fn levenshtein_chars(a: &[char], b: &[char]) -> usize {
    let m = a.len();
    let n = b.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

fn find_char_substring(haystack: &str, needle: &str) -> Option<usize> {
    let byte_idx = haystack.find(needle)?;
    Some(haystack[..byte_idx].chars().count())
}

fn subrange_center(item: &OcrItem, start_char: usize, end_char: usize) -> (i32, i32) {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut matched_any = false;

    for sp in &item.word_spans {
        if sp.char_end > start_char && sp.char_start < end_char {
            min_x = min_x.min(sp.bbox[0]);
            min_y = min_y.min(sp.bbox[1]);
            max_x = max_x.max(sp.bbox[0] + sp.bbox[2]);
            max_y = max_y.max(sp.bbox[1] + sp.bbox[3]);
            matched_any = true;
        }
    }

    if matched_any {
        ((min_x + max_x) / 2, (min_y + max_y) / 2)
    } else {
        (item.x, item.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_words_join_without_spaces_and_split_wide_gaps() {
        let words = vec![
            RawWord { text: "充".into(), x: 250.0, y: 200.0, w: 12.0, h: 14.0 },
            RawWord { text: "值".into(), x: 264.0, y: 200.0, w: 12.0, h: 14.0 },
            RawWord { text: "退".into(), x: 330.0, y: 200.0, w: 12.0, h: 14.0 },
            RawWord { text: "款".into(), x: 344.0, y: 200.0, w: 12.0, h: 14.0 },
        ];
        let segs = split_and_normalize_line(&words, 1.0, 414, 780);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].text, "充值");
        assert_eq!(segs[1].text, "退款");
    }

    #[test]
    fn english_words_preserve_space() {
        let words = vec![
            RawWord { text: "My".into(), x: 20.0, y: 20.0, w: 20.0, h: 14.0 },
            RawWord { text: "Orders".into(), x: 45.0, y: 20.0, w: 40.0, h: 14.0 },
        ];
        let segs = split_and_normalize_line(&words, 1.0, 414, 780);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].text, "My Orders");
    }

    #[test]
    fn substring_click_targets_matched_words_not_leading_icon() {
        let words = vec![
            RawWord { text: "國".into(), x: 29.0, y: 643.0, w: 16.0, h: 18.0 },
            RawWord { text: "订".into(), x: 58.0, y: 645.0, w: 14.0, h: 14.0 },
            RawWord { text: "单".into(), x: 73.0, y: 645.0, w: 14.0, h: 14.0 },
            RawWord { text: "记".into(), x: 88.0, y: 645.0, w: 14.0, h: 14.0 },
            RawWord { text: "录".into(), x: 103.0, y: 645.0, w: 14.0, h: 14.0 },
        ];
        let segs = split_and_normalize_line(&words, 1.0, 414, 780);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].text, "國订单记录");

        let hit = find_ocr_target(&segs, "订单记录", 1).unwrap();
        // Should center on x=[58..117] -> ~87, NOT pulled left to icon x=29
        assert!(hit.x >= 84 && hit.x <= 90, "expected center ~87, got {}", hit.x);
    }

    #[test]
    fn occurrence_selects_nth_match() {
        let items = vec![
            OcrItem { id: 1, text: "详情".into(), x: 100, y: 100, bbox: [80, 90, 40, 20], norm: [250, 125], word_spans: vec![] },
            OcrItem { id: 2, text: "详情".into(), x: 100, y: 200, bbox: [80, 190, 40, 20], norm: [250, 250], word_spans: vec![] },
        ];
        let hit2 = find_ocr_target(&items, "详情", 2).unwrap();
        assert_eq!(hit2.y, 200);
        assert!(find_ocr_target(&items, "详情", 3).is_err());
    }

    #[test]
    fn fuzzy_fallback_recovers_single_char_ocr_typos_but_guards_short_labels() {
        let words_msg = vec![
            RawWord { text: "O".into(), x: 29.0, y: 395.0, w: 16.0, h: 16.0 },
            RawWord { text: "站".into(), x: 58.0, y: 397.0, w: 14.0, h: 14.0 },
            RawWord { text: "内".into(), x: 73.0, y: 397.0, w: 14.0, h: 14.0 },
            RawWord { text: "清".into(), x: 88.0, y: 397.0, w: 14.0, h: 14.0 },
            RawWord { text: "息".into(), x: 103.0, y: 397.0, w: 14.0, h: 14.0 },
        ];
        let mut items = split_and_normalize_line(&words_msg, 1.0, 414, 780);
        items.push(OcrItem {
            id: 2,
            text: "优恿券".into(),
            x: 80,
            y: 466,
            bbox: [58, 458, 46, 14],
            norm: [193, 597],
            word_spans: vec![],
        });
        items.push(OcrItem {
            id: 3,
            text: "欠些补缴".into(),
            x: 350,
            y: 630,
            bbox: [320, 620, 60, 16],
            norm: [845, 808],
            word_spans: vec![],
        });
        items.push(OcrItem {
            id: 4,
            text: "首尔".into(),
            x: 50,
            y: 750,
            bbox: [35, 740, 30, 14],
            norm: [120, 960],
            word_spans: vec![],
        });

        let hit_coupon = find_ocr_target(&items, "优惠券", 1).unwrap();
        assert_eq!(hit_coupon.match_type, "fuzzy");
        assert_eq!(hit_coupon.matched_text, "优恿券");

        let hit_arrears = find_ocr_target(&items, "欠费补缴", 1).unwrap();
        assert_eq!(hit_arrears.match_type, "fuzzy");
        assert_eq!(hit_arrears.matched_text, "欠些补缴");

        let hit_msg = find_ocr_target(&items, "站内消息", 1).unwrap();
        assert_eq!(hit_msg.match_type, "fuzzy");
        // Click center should land on "站内清息" (~87), ignoring leading "O" icon at x=29
        assert!(hit_msg.x >= 84 && hit_msg.x <= 90, "got {}", hit_msg.x);

        // 2-char query must NOT fuzzy-match "首尔"
        assert!(find_ocr_target(&items, "首页", 1).is_err());
    }
}
