use mcpserve::Tool;

pub mod schedule;

pub fn all() -> Vec<Tool> {
    let mut v = Vec::new();
    v.extend(schedule::tools());
    v
}
