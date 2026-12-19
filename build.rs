fn main() {
    // embeds the icon and version info (NiriWin.rc) into the exe
    embed_resource::compile("NiriWin.rc", embed_resource::NONE);
}
