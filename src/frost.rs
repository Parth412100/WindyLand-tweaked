//! Frozen frosted backdrop for the open panel.
//!
//! A layered window cannot use DWM acrylic, so the screen area behind the
//! expanded notch is grabbed with GDI on each open, downscaled, box-blurred
//! in software and handed to Gfx as a bitmap. It is a snapshot: the next open
//! takes a fresh one. Anything the capture cannot see (secondary monitors,
//! off-screen areas) returns None and the caller falls back to the opaque
//! panel.

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

pub struct Snapshot {
    pub w: usize,
    pub h: usize,
    /// Opaque BGRA, top-down.
    pub px: Vec<u8>,
}

/// Grab `w` x `h` physical pixels at screen (x, y). Only pixels on the
/// primary monitor are read (the screen DC's coordinate space); anything
/// else returns None so the caller can fall back to the opaque panel.
pub fn capture(x: i32, y: i32, w: i32, h: i32) -> Option<Snapshot> {
    unsafe {
        if w < 16 || h < 16 {
            return None;
        }
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        if x < 0 || y < 0 || x.checked_add(w)? > sw || y.checked_add(h)? > sh {
            return None;
        }
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let mut ok = false;
        let mut px = Vec::new();
        if let Ok(dib) = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                let old = SelectObject(mem, dib);
                ok = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY).is_ok();
                // Copy while the DIB is still alive: DeleteObject frees `bits`.
                if ok {
                    let n = (w as usize) * (h as usize) * 4;
                    px = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
                }
                SelectObject(mem, old);
            }
            let _ = DeleteObject(dib);
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p[3] = 255;
        }
        Some(Snapshot { w: w as usize, h: h as usize, px })
    }
}

/// Debug helper (WINDYLAND_FROST_DUMP): write the blurred grab as a 32-bit
/// top-down BMP so the capture output can be eyeballed.
pub fn dump_bmp(path: &str, snap: &Snapshot) {
    let row = (snap.w * 4) as u32;
    let size = 54 + row * snap.h as u32;
    let mut f = Vec::with_capacity(size as usize);
    f.extend_from_slice(b"BM");
    f.extend_from_slice(&size.to_le_bytes());
    f.extend_from_slice(&[0, 0, 0, 0]);
    f.extend_from_slice(&54u32.to_le_bytes());
    f.extend_from_slice(&40u32.to_le_bytes());
    f.extend_from_slice(&(snap.w as i32).to_le_bytes());
    f.extend_from_slice(&(-(snap.h as i32)).to_le_bytes());
    f.extend_from_slice(&1u16.to_le_bytes());
    f.extend_from_slice(&32u16.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&(row * snap.h as u32).to_le_bytes());
    f.extend_from_slice(&[0u8; 16]);
    f.extend_from_slice(&snap.px);
    let _ = std::fs::write(path, f);
}

/// Half-size box downsample, then a two-pass box blur. `scale` is the window
/// DPI factor, so the blur stays ~14 DIP across displays.
pub fn blurred(snap: &Snapshot, scale: f32) -> Snapshot {
    let w = (snap.w / 2).max(1);
    let h = (snap.h / 2).max(1);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut cnt = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(snap.w - 1);
                    let sy = (y * 2 + dy).min(snap.h - 1);
                    let i = (sy * snap.w + sx) * 4;
                    for c in 0..4 {
                        acc[c] += snap.px[i + c] as u32;
                    }
                    cnt += 1;
                }
            }
            let o = (y * w + x) * 4;
            for c in 0..3 {
                px[o + c] = (acc[c] / cnt) as u8;
            }
            px[o + 3] = 255;
        }
    }
    let mut out = Snapshot { w, h, px };
    let r = ((7.0 * scale).round() as usize).clamp(3, 32);
    blur_axis(&mut out, r, true);
    blur_axis(&mut out, r, false);
    // Acrylic lifts saturation a little, so the colours behind stay readable
    // through the tint instead of greying to mush.
    for p in out.px.chunks_exact_mut(4) {
        let l = (p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000;
        for c in 0..3 {
            let v = l as i32 + (p[c] as i32 - l as i32) * 3 / 2;
            p[c] = v.clamp(0, 255) as u8;
        }
    }
    out
}

fn blur_axis(snap: &mut Snapshot, r: usize, horizontal: bool) {
    let (w, h) = (snap.w, snap.h);
    let (len, lines, step) = if horizontal { (w, h, 4) } else { (h, w, w * 4) };
    let mut tmp = snap.px.clone();
    let div = (2 * r + 1) as u32;
    for line in 0..lines {
        let base = if horizontal { line * w * 4 } else { line * 4 };
        for c in 0..3 {
            let at = |i: usize| base + i * step + c;
            let mut sum = (r as u32 + 1) * snap.px[at(0)] as u32;
            for k in 1..=r {
                sum += snap.px[at(k.min(len - 1))] as u32;
            }
            for i in 0..len {
                tmp[at(i)] = (sum / div) as u8;
                sum += snap.px[at((i + r + 1).min(len - 1))] as u32;
                sum -= snap.px[at(i.saturating_sub(r))] as u32;
            }
        }
    }
    snap.px = tmp;
    for p in snap.px.chunks_exact_mut(4) {
        p[3] = 255;
    }
}
