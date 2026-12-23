use super::*;
pub const MOUSE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/side"));
pub const FRONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/front"));
pub const BOARD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keyboard"));

// AlphaBlend stretches with nearest neighbour, so small keyboard legends can
// disappear. Reduce the build time premultiplied BGRA into the temporary DIB
// directly. Sampling all four channels together keeps the transparent rim clean.
fn reduce(pixels: &[u8], stride: usize, dst: &mut [u8], width: usize) {
    let rows = pixels.len() / stride;
    let height = dst.len() / width;
    let sample = |i: usize, count: usize, source: usize| {
        (((2 * i + 1) * source) / (2 * count))
            .saturating_sub(1)
            .min(source - 2)
    };
    let channels = |a: u32, b: u32, c: u32, d: u32| {
        let mask = 0x00ff00ff;
        (((a & mask) + (b & mask) + (c & mask) + (d & mask) + 0x00020002) >> 2) & mask
    };
    let pixels = pixels.as_chunks::<4>().0;
    for (y, row) in dst.chunks_exact_mut(width).enumerate() {
        let base = sample(y, height, rows) * stride / 4;
        for (x, out) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let p = base + sample(x, width / 4, stride / 4);
            let q = p + stride / 4;
            let [a, b, c, d] = [p, p + 1, q, q + 1].map(|i| u32::from_le_bytes(pixels[i]));
            let colour = channels(a, b, c, d) | (channels(a >> 8, b >> 8, c >> 8, d >> 8) << 8);
            out.copy_from_slice(&colour.to_le_bytes());
        }
    }
}

pub unsafe fn put(dc: HDC, art: &'static [u8], r: RECT) -> bool {
    let sw = i32::from_le_bytes(art[..4].try_into().unwrap());
    let sh = i32::from_le_bytes(art[4..8].try_into().unwrap());
    let (dw, dh) = (r.right - r.left, r.bottom - r.top);
    if sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0 || art.len() != 8 + (sw * sh * 4) as usize {
        return false;
    }
    let small = sw * 2 >= dw * 3 && sh * 2 >= dh * 3;
    let (w, h) = if small { (dw, dh) } else { (sw, sh) };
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
    let source = CreateCompatibleDC(dc);
    if source.is_null() || ptr.is_null() {
        if !source.is_null() {
            DeleteDC(source);
        }
        DeleteObject(bitmap);
        return false;
    }
    let dest = std::slice::from_raw_parts_mut(ptr.cast::<u8>(), (w * h * 4) as usize);
    if small {
        reduce(&art[8..], sw as usize * 4, dest, w as usize * 4);
    } else {
        dest.copy_from_slice(&art[8..]);
    }
    let old = SelectObject(source, bitmap);
    let result = AlphaBlend(
        dc,
        r.left,
        r.top,
        dw,
        dh,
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

#[cfg(test)]
mod tests {
    use super::reduce;

    #[test]
    fn downsample_preserves_premultiplied_channels_and_row_order() {
        let pixels = [
            0, 0, 0, 0, 40, 80, 140, 200, 0, 0, 0, 0, 40, 80, 140, 200, 255, 255, 255, 255, 255,
            255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        ];
        let mut output = [0u8; 8];
        reduce(&pixels, 8, &mut output, 4);
        assert_eq!(output, [20, 40, 70, 100, 255, 255, 255, 255]);
    }
}
