use shelf::art::*;
use shelf::images::{load, save_png};
use std::path::Path;

fn main() {
    let out = Path::new("/tmp/shelf-art");
    save_png(&out.join("tile-shelf.png"), &tile(Icon::Shelf, 472, rgb(0x4aa3f5), rgb(0x1f5aa8))).unwrap();
    save_png(&out.join("tile-recent.png"), &tile(Icon::Recent, 472, rgb(0xffb25a), rgb(0xe0663a))).unwrap();
    save_png(&out.join("tile-settings.png"), &tile(Icon::Settings, 472, rgb(0x8a93a6), rgb(0x454b5a))).unwrap();
    let lib = Path::new("samples/library");
    let a = load(&lib.join("Picture books/Level A/Red, Blue, Yellow/cover.jpg"), (640, 480)).unwrap();
    let b = load(&lib.join("Songs/Morning songs/cover.png"), (640, 480)).unwrap();
    let c = load(&Path::new("store/cover.png"), (640, 480)).unwrap();
    save_png(&out.join("card.png"), &cover_card(&c, 572, 324, 44.0, true)).unwrap();
    save_png(&out.join("folder.png"), &folder_card(572, 324, 44.0, rgb(0x3a4a6b), &[a, b, c])).unwrap();
}
