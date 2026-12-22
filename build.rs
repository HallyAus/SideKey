use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Only render the in-tree vector drawings. The runtime consumes
    // premultiplied BGRA directly, so it needs no SVG or font libraries.
    for (name, width) in [("front", 256), ("side", 420), ("keyboard", 1260)] {
        let path = format!("assets/{name}.svg");
        println!("cargo:rerun-if-changed={path}");
        let data = fs::read(&path).expect("Missing SideKey illustration");
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
            .expect("Invalid SideKey illustration");
        let scale = width as f32 / tree.size().width();
        let height = (tree.size().height() * scale).round() as u32;
        let mut pixels = tiny_skia::Pixmap::new(width, height).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        let mut surface = Vec::with_capacity(8 + pixels.data().len());
        surface.extend(width.to_le_bytes());
        surface.extend(height.to_le_bytes());
        for &[r, g, b, a] in pixels.data().as_chunks::<4>().0 {
            surface.extend([b, g, r, a]);
        }
        fs::write(out.join(name), surface).unwrap();
    }

    for file in ["SideKey.rc", "SideKey.ico", "SideKey.manifest"] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-env-changed=RC");
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let bin = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join(r"Windows Kits\10\bin");
            bin.read_dir()
                .ok()?
                .flatten()
                .map(|dir| dir.path().join(r"x64\rc.exe"))
                .filter(|file| file.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    let resource = out.join("SideKey.res");
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&resource)
        .arg("SideKey.rc")
        .status()
        .expect("Install the Windows SDK or set RC to the path to rc.exe");
    assert!(status.success(), "Windows resource compilation failed");
    println!("cargo:rustc-link-arg={}", resource.display());
}
