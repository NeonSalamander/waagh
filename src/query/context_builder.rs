use crate::query::formatter::RankedResult;

/// Assembles a context for an LLM from ranked chunks.
/// Example: joins texts and trims by an approximate character limit.
pub fn build_context(results: &[RankedResult], max_chars: usize) -> String {
    let mut context = String::new();
    for r in results {
        let chunk = if r.section.is_some() {
            format!(
                "Source: {} ({}–{})\n{}\n\n",
                r.source, r.line_start, r.line_end, r.text
            )
        } else {
            format!("Source: {}\n{}\n\n", r.source, r.text)
        };
        if context.len() + chunk.len() > max_chars && !context.is_empty() {
            break;
        }
        context.push_str(&chunk);
    }
    context.trim().to_string()
}
