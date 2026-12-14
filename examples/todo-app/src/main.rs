use lumivy::render_app;
use lumivy_todo_app::app;

const APP_CSS: &str = "\
body{font-family:system-ui,sans-serif;margin:0;background:#f7f8fa;color:#18181b}\
header{padding:.85rem 1.25rem;background:#fff;border-bottom:1px solid #e4e4e7;font-weight:600}\
.page{max-width:36rem;margin:0 auto;padding:1.5rem 1rem;display:flex;flex-direction:column;gap:1rem}\
.todo-form{display:flex;gap:.75rem}\
.todo-form input{flex:1;font:inherit;padding:.6rem .85rem;border:1px solid #d4d4d8;border-radius:.5rem}\
.todo-list{display:flex;flex-direction:column;gap:.6rem}\
.todo-row{display:flex;justify-content:space-between;align-items:center;padding:.75rem 1rem;background:#fff;border:1px solid #e4e4e7;border-radius:.65rem}\
.btn-primary{font:inherit;padding:.6rem 1.1rem;border:none;border-radius:.5rem;background:#18181b;color:#fff;cursor:pointer}\
.btn-ghost{font:inherit;padding:.4rem .75rem;border:none;border-radius:.4rem;background:transparent;color:#52525b;cursor:pointer}";

fn main() {
    let html = render_app(|| app().0);
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{APP_CSS}</style></head><body><div id=\"app\">{}</div></body></html>",
        html
    );
}
