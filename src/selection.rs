use windows_sys::Win32::Foundation::RECT;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
impl Area {
    pub fn width(self) -> i32 {
        self.r - self.l
    }
    pub fn height(self) -> i32 {
        self.b - self.t
    }
    pub fn valid(self) -> bool {
        self.r > self.l && self.b > self.t
    }
    pub fn rect(self) -> RECT {
        RECT {
            left: self.l,
            top: self.t,
            right: self.r,
            bottom: self.b,
        }
    }
    pub fn drag(self, x: i32, y: i32) -> Drag {
        let edge = |p: i32, a: i32, b: i32| {
            if (p - a).abs() <= 7 && (p - a).abs() <= (p - b).abs() {
                -1
            } else if (p - b).abs() <= 7 {
                1
            } else {
                0
            }
        };
        if self.valid()
            && (self.l - 5..=self.r + 5).contains(&x)
            && (self.t - 5..=self.b + 5).contains(&y)
        {
            let (dx, dy) = (edge(x, self.l, self.r), edge(y, self.t, self.b));
            if dx == 0 && dy == 0 {
                return Drag::Move(x - self.l, y - self.t);
            }
            Drag::Resize(self, dx, dy)
        } else {
            Drag::New(x, y)
        }
    }
}
#[derive(Clone, Copy)]
pub enum Drag {
    New(i32, i32),
    Move(i32, i32),
    Resize(Area, i32, i32),
}
impl Drag {
    pub fn update(self, old: Area, x: i32, y: i32, w: i32, h: i32) -> Area {
        let (x, y) = (x.clamp(0, w), y.clamp(0, h));
        match self {
            Self::New(a, b) => Area {
                l: a.min(x),
                t: b.min(y),
                r: a.max(x),
                b: b.max(y),
            },
            Self::Move(a, b) => {
                let l = (x - a).clamp(0, w - old.width());
                let t = (y - b).clamp(0, h - old.height());
                Area {
                    l,
                    t,
                    r: l + old.width(),
                    b: t + old.height(),
                }
            }
            Self::Resize(mut s, dx, dy) => {
                if dx < 0 {
                    s.l = x.min(s.r - 1)
                } else if dx > 0 {
                    s.r = x.max(s.l + 1)
                }
                if dy < 0 {
                    s.t = y.min(s.b - 1)
                } else if dy > 0 {
                    s.b = y.max(s.t + 1)
                }
                s
            }
        }
    }
}
#[test]
fn reverse_move_resize() {
    let s = Area::default();
    let a = s.drag(90, 80).update(s, 20, 10, 100, 100);
    assert_eq!((a.width(), a.height()), (70, 70));
    let b = a.drag(50, 50).update(a, -8, 200, 100, 100);
    assert_eq!(
        b,
        Area {
            l: 0,
            t: 30,
            r: 70,
            b: 100
        }
    );
    let c = b.drag(70, 30).update(b, 80, 20, 100, 100);
    assert_eq!((c.width(), c.height()), (80, 80));
    assert_eq!(c.drag(0, 50).update(c, 100, 50, 100, 100).width(), 1);
}
