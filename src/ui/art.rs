use super::*;
pub const MOUSE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/side"));
pub const FRONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/front"));
pub const BOARD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keyboard"));

pub unsafe fn put(dc: HDC, art: &'static [u8], r: RECT) -> bool {
    let w = i32::from_le_bytes(art[..4].try_into().unwrap());
    let h = i32::from_le_bytes(art[4..8].try_into().unwrap());
    if w == 0 || h == 0 || art.len() != 8 + (w * h * 4) as usize {
        return false;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut ptr = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
    if bitmap.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(art[8..].as_ptr(), ptr as *mut u8, art.len() - 8);
    let source = CreateCompatibleDC(dc);
    let old = SelectObject(source, bitmap);
    let result = AlphaBlend(
        dc,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        source,
        0,
        0,
        w,
        h,
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        },
    );
    SelectObject(source, old);
    DeleteObject(bitmap);
    DeleteDC(source);
    result != 0
}
