//! vcode's wordmark on the new-session page: its name, set large and centred where upstream's
//! OpenCode wordmark stood (`features/egg`, with the lodger in its "e"). The egg keeps its pin
//! board and Brick Breaker for the Dev stories; nothing on this page opens it.

use rune::{El, TextStyle, col, text};
use vcode_ui::palette::Pal;

/// The wordmark's row: as tall as the OpenCode mark's box, the name centred, as quiet.
pub fn wordmark(p: &Pal) -> El {
    let ink = p.text.alpha(p.text.a * 0.32);
    col().key("wordmark-row").w_full().h(96.0).center().child(
        text("vcode").key("vcode-wordmark").font(TextStyle::new(56.0, 500.0).lh(96.0).tracking(-2.0)).color(ink),
    )
}