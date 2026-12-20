//! 给 voc-client.exe 嵌入应用图标（第 99-5 项）。RNNoise 的编译挪到了 voc-core（第 100 项）。
include!("../../deploy/windows/ico_res.rs");

fn main() {
    embed_icon(std::path::Path::new("../../deploy/windows/Assets/voc.ico"));
}
