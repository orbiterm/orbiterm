//! Where things are on the desktop, the same words for both systems: one space with `y` down from the top left of the primary
//! screen, in points on the Mac and in pixels on Windows. Her page has points of its own, `scale` of these to each (`View`).

/// A rectangle, `x`/`y` its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn max_x(&self) -> f64 {
        self.x + self.w
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.h
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.max_x() && y >= self.y && y < self.max_y()
    }

    /// How much of the two is the same place: 0 where they don't meet.
    pub fn shared(&self, o: &Rect) -> f64 {
        let w = self.max_x().min(o.max_x()) - self.x.max(o.x);
        let h = self.max_y().min(o.max_y()) - self.y.max(o.y);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }
}

/// One of the screens.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub id: i64,
    pub frame: Rect,
    /// Without the menu bar and the Dock, or the taskbar.
    pub visible: Rect,
    /// Units of the desktop to one of a page's points: 1 on the Mac.
    pub scale: f64,
}

/// A window of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Win {
    pub number: i64,
    /// One of the app's.
    pub own: bool,
    pub rect: Rect,
}

/// The app's main window: what its surfaces are laid out in.
#[derive(Clone, Copy, Debug)]
pub struct Main {
    pub frame: Rect,
    pub number: i64,
    /// On the screen, not minimised or hidden.
    pub visible: bool,
    pub scale: f64,
}

/// The part of the desktop her page covers.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub frame: Rect,
    pub scale: f64,
}

impl View {
    /// The page's size in its own points.
    pub fn size(&self) -> (f64, f64) {
        (self.frame.w / self.scale, self.frame.h / self.scale)
    }

    /// A place of the desktop in the page's points.
    pub fn point(&self, (x, y): (f64, f64)) -> (f64, f64) {
        ((x - self.frame.x) / self.scale, (y - self.frame.y) / self.scale)
    }

    pub fn rect(&self, r: &Rect) -> Rect {
        let (x, y) = self.point((r.x, r.y));
        Rect { x, y, w: r.w / self.scale, h: r.h / self.scale }
    }

    /// The page's point on the desktop; None outside the page.
    pub fn desktop(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (dx, dy) = (self.frame.x + x * self.scale, self.frame.y + y * self.scale);
        self.frame.contains(dx, dy).then_some((dx, dy))
    }
}

/// News of the system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Note {
    /// The app came to the front, or went behind.
    Active(bool),
    /// The app was hidden or shown again.
    #[cfg(target_os = "macos")]
    Hidden,
    /// Another app came to the front.
    Front,
    /// A screen came, went, or changed its size, place or scale.
    Screens,
    /// The displays went to sleep or were locked (false), or are back.
    Awake(bool),
}
