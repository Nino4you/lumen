use lumivy::render_app;
use lumivy_demo::app;

const APP_CSS: &str = "\
body{font-family:system-ui,sans-serif;margin:0;background:#f7f8fa;color:#18181b}\
header{padding:.85rem 1.25rem;background:#fff;border-bottom:1px solid #e4e4e7;font-weight:600}\
.page{max-width:34rem;margin:2rem auto;padding:0 1rem;display:grid;gap:1rem}\
.card{background:#fff;border:1px solid #e4e4e7;border-radius:.75rem;padding:1rem}\
button{font:inherit;padding:.6rem 1.1rem;border:none;border-radius:.5rem;background:#18181b;color:#fff;cursor:pointer}\
button:hover{opacity:.88}";

fn main() {
    let html = render_app(|| app().0);
    println!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><style>{APP_CSS}</style></head><body><div id=\"app\">{}</div></body></html>",
        html
    );
}
