//! `format=flowed` text (RFC 3676) as the lines its writer meant.

/// Joins the soft line breaks of `format=flowed` text: a line that ends in a space goes on in
/// the next line of the same quote depth. Quote markers become one `>` per level and a space;
/// space-stuffing goes. `delsp`: `DelSp=yes`, so the space before a soft break goes too. Other
/// line breaks stay. The signature line `-- ` never flows.
pub(crate) fn unflow(text: &str, delsp: bool) -> String {
    let mut out = String::with_capacity(text.len());
    // The depth and text of the paragraph that is still open (its last line was soft).
    let mut open: Option<usize> = None;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let depth = line.bytes().take_while(|&b| b == b'>').count();
        let content = &line[depth..];
        let content = content.strip_prefix(' ').unwrap_or(content);
        let soft = content.ends_with(' ') && content != "-- ";
        match open {
            Some(d) if d == depth => {}
            Some(_) => {
                // A soft line before a change of depth ends its paragraph (RFC 3676 4.5).
                out.push('\n');
                push_prefix(&mut out, depth);
            }
            None => push_prefix(&mut out, depth),
        }
        if soft {
            out.push_str(if delsp {
                &content[..content.len() - 1]
            } else {
                content
            });
            open = Some(depth);
        } else {
            out.push_str(content);
            out.push('\n');
            open = None;
        }
    }
    // `split` gives one more line after the last line break.
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    if text.ends_with('\n') && open.is_none() {
        out.truncate(out.trim_end_matches('\n').len());
        out.push('\n');
    }
    out
}

fn push_prefix(out: &mut String, depth: usize) {
    if depth > 0 {
        out.extend(std::iter::repeat_n('>', depth));
        out.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_breaks_join_and_hard_breaks_stay() {
        let text = "Hi Lina,\r\n\r\nThe gate changed to B12 and the flight now \r\nleaves at 8:15pm. Same \r\nterminal.\r\nSee you there.\r\n\r\n-- \r\nOmar\r\n";
        assert_eq!(
            unflow(text, false),
            "Hi Lina,\n\nThe gate changed to B12 and the flight now leaves at 8:15pm. Same terminal.\nSee you there.\n\n-- \nOmar\n"
        );
    }

    #[test]
    fn delsp_removes_the_space_before_a_soft_break() {
        // Long words that a writer cut with DelSp=yes.
        assert_eq!(unflow("Unbelieva \r\nble.\r\n", true), "Unbelievable.\n");
        assert_eq!(unflow("Unbelieva \r\nble.\r\n", false), "Unbelieva ble.\n");
    }

    #[test]
    fn quotes_flow_inside_their_depth_and_stuffing_goes() {
        let text = "> On Tue, Lina wrote:\r\n>> Can you book \r\n>> the car?\r\n> Sure, \r\n>> stray\r\n  From here\r\n";
        assert_eq!(
            unflow(text, false),
            "> On Tue, Lina wrote:\n>> Can you book the car?\n> Sure, \n>> stray\n From here\n"
        );
    }

    #[test]
    fn odd_input_never_panics() {
        for text in [
            "", " ", "\n", ">", "> ", ">>> \n", "-- ", " \r", "é \n", "\r\n\r\n",
        ] {
            let _ = unflow(text, true);
            let _ = unflow(text, false);
        }
        assert_eq!(unflow("no break", false), "no break");
        assert_eq!(unflow("soft at end ", false), "soft at end ");
    }
}
