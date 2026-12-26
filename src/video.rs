use super::*;
use eframe::{
    egui,
    glow::{HasContext, Texture},
};
use std::ffi::{CString, c_char, c_void};
unsafe extern "C" {
    fn player_open(path: *const c_char, texture: u32, w: i32, h: i32) -> *mut c_void;
    fn player_close(p: *mut c_void);
    fn player_pause(p: *mut c_void, pause: i32);
    fn player_draw(p: *mut c_void) -> i32;
}
struct Player(*mut c_void);
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { player_close(self.0) }
    }
}
pub struct Slot {
    texture: Texture,
    pub id: egui::TextureId,
    player: Option<Player>,
    pub item: Option<u64>,
    ready: bool,
    pub paused: bool,
}
impl Slot {
    pub fn new(frame: &mut eframe::Frame) -> Result<Self> {
        let texture =
            unsafe { frame.gl().unwrap().create_texture() }.map_err(anyhow::Error::msg)?;
        let id = frame.register_native_glow_texture(texture);
        Ok(Self {
            texture,
            id,
            player: None,
            item: None,
            ready: false,
            paused: false,
        })
    }
    pub fn start(&mut self, item: u64, path: &Path, w: usize, h: usize) -> Result<()> {
        self.stop();
        let path = CString::new(path.canonicalize()?.as_os_str().as_encoded_bytes())?;
        let p = unsafe { player_open(path.as_ptr(), self.texture.0.get(), w as _, h as _) };
        ensure!(!p.is_null(), "Could not initialize libmpv");
        self.player = Some(Player(p));
        self.item = Some(item);
        self.ready = false;
        self.paused = false;
        Ok(())
    }
    pub fn toggle(&mut self) {
        if let Some(p) = &self.player {
            self.paused = !self.paused;
            unsafe { player_pause(p.0, self.paused as i32) }
        }
    }
    pub fn draw(&mut self) -> Result<bool> {
        if let Some(p) = &self.player {
            let result = unsafe { player_draw(p.0) };
            ensure!(result >= 0, "Video playback failed");
            self.ready |= result == 1;
            return Ok(self.ready);
        }
        Ok(false)
    }
    pub fn stop(&mut self) {
        self.player = None;
        self.item = None;
    }
}
