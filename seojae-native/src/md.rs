//! Markdown(.md) → HTML. 만든 HTML은 EPUB 장과 같은 자체 조판기(`flow::html_to_blocks`)로 그립니다.
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};
use std::collections::HashMap;

/// MD 문서에 입히는 기본 서식. 제목 크기·굵게·목록·인용 여백 등은 조판기가 이미 태그별로 처리하므로
/// 여기서는 GitHub 비슷한 모양(제목 밑줄, 인용 왼쪽 선, 코드 바탕)만 더합니다.
/// 색을 정하지 않은 테두리는 테마의 흐린 글자색으로 그려지고, 밝은 바탕색은 어두운 테마에서 옅게 칠해집니다.
pub const CSS: &str = "
h1, h2 { border-bottom: 1px solid; padding-bottom: 0.25em; }
h1, h2, h3, h4, h5, h6 { margin-top: 1.3em; margin-bottom: 0.6em; }
p { margin-top: 0; margin-bottom: 0.8em; }
blockquote { margin-left: 0; margin-right: 0; padding-left: 1em; border-left: 4px solid; }
pre { background-color: #f2f3f5; padding: 0.6em 0.9em; margin-left: 0; margin-right: 0; }
code { background-color: #d3d7dd; }
.tbl p { margin-top: 0; margin-bottom: 0.3em; }
.tbl p.th { font-weight: bold; border-bottom: 1px solid; padding-bottom: 0.2em; }
.tbl { margin-bottom: 0.8em; }
span.sep { color: #9a9a9a; }
";

/// GitHub식 제목 id: 소문자로, 글자·숫자·`-`·`_`만 남기고 빈칸은 `-`로
fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

pub fn to_html(src: &str) -> String {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut events: Vec<Event> = Parser::new_ext(src, opts).collect();

    // 제목마다 id를 붙여 `[링크](#제목)`과 목차 이동이 되게 합니다 (같은 제목은 -1, -2 …).
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut i = 0;
    while i < events.len() {
        if matches!(&events[i], Event::Start(Tag::Heading { id: None, .. })) {
            let mut text = String::new();
            let mut j = i + 1;
            while j < events.len() && !matches!(events[j], Event::End(TagEnd::Heading(_))) {
                if let Event::Text(t) | Event::Code(t) = &events[j] {
                    text.push_str(t);
                }
                j += 1;
            }
            let base = slug(&text);
            let n = used.entry(base.clone()).or_insert(0);
            let new_id = if *n == 0 { base } else { format!("{base}-{n}") };
            *n += 1;
            if let Event::Start(Tag::Heading { id, .. }) = &mut events[i] {
                *id = Some(CowStr::from(new_id));
            }
            i = j;
        }
        i += 1;
    }

    // 맨 앞의 YAML 머리말(--- … ---)은 보여 주지 않고, 할 일 상자는 글자로 바꿉니다
    // (조판기는 <input>을 그리지 않음).
    // 표는 조판기에 칸 맞춤이 없어서, 한 줄에 한 행씩 칸을 │로 나눠 보여 줍니다 (머리 행은 굵게, 밑줄).
    let mut in_meta = false;
    let mut first_cell = true;
    let html_ev = |s: &'static str| Some(Event::Html(CowStr::from(s)));
    let events = events.into_iter().filter_map(|e| match e {
        _ if in_meta && !matches!(e, Event::End(TagEnd::MetadataBlock(_))) => None,
        Event::Start(Tag::Table(_)) => html_ev("<div class=\"tbl\">"),
        Event::End(TagEnd::Table) => html_ev("</div>"),
        Event::Start(Tag::TableHead) => {
            first_cell = true;
            html_ev("<p class=\"th\">")
        }
        Event::Start(Tag::TableRow) => {
            first_cell = true;
            html_ev("<p class=\"tr\">")
        }
        Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => html_ev("</p>"),
        Event::Start(Tag::TableCell) => {
            if std::mem::take(&mut first_cell) {
                None
            } else {
                html_ev("<span class=\"sep\">  │  </span>")
            }
        }
        Event::End(TagEnd::TableCell) => None,
        Event::Start(Tag::MetadataBlock(_)) => {
            in_meta = true;
            None
        }
        Event::End(TagEnd::MetadataBlock(_)) => {
            in_meta = false;
            None
        }
        Event::TaskListMarker(done) => Some(Event::Text(CowStr::from(if done {
            "☑ "
        } else {
            "☐ "
        }))),
        e => Some(e),
    });
    let mut out = String::with_capacity(src.len() * 3 / 2);
    html::push_html(&mut out, events);
    // 코드 블록 안의 <code>는 <samp>로: 위 CSS의 code 바탕색이 코드 블록 바탕 위에 겹치지 않게
    out.replace("<pre><code", "<pre><samp")
        .replace("</code></pre>", "</samp></pre>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_get_ids() {
        let h = to_html("# 첫 제목\n\n## Hello, World!\n\n## Hello, World!\n");
        assert!(h.contains(r#"<h1 id="첫-제목">"#), "{h}");
        assert!(h.contains(r#"<h2 id="hello-world">"#), "{h}");
        assert!(h.contains(r#"<h2 id="hello-world-1">"#), "{h}");
    }

    #[test]
    fn blocks_and_tasks() {
        let h = to_html(
            "---\ntitle: x\n---\n\n- [x] 끝\n- [ ] 할 일\n\n```rust\nfn a() {}\n```\n\n`짧은 코드`\n",
        );
        assert!(!h.contains("title: x"), "{h}");
        assert!(h.contains("☑ 끝") && h.contains("☐ 할 일"), "{h}");
        assert!(
            h.contains("<pre><samp") && h.contains("</samp></pre>"),
            "{h}"
        );
        assert!(h.contains("<code>짧은 코드</code>"), "{h}");
    }

    #[test]
    fn table_rows() {
        let h = to_html("| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(
            h.contains(r#"<p class="th">a<span class="sep">  │  </span>b</p>"#),
            "{h}"
        );
        assert!(
            h.contains(r#"<p class="tr">1<span class="sep">  │  </span>2</p>"#),
            "{h}"
        );
        assert!(!h.contains("<td") && !h.contains("<th"), "{h}");
    }
}
