//! What a selection rectangle takes: dragged one way, all that is wholly inside it; the other way, all that it touches.
//! Triangles and lines are tested in clip space, so what is behind the eye can't wrap round into view.

use glam::{DMat4, DVec4};

/// The rectangle in the view (-1 to 1 each way), through the camera it was drawn in.
pub struct Marquee {
    view: DMat4,
    /// a point is inside when it is on the near side of all: the four sides, then nearest and farthest
    planes: [DVec4; 6],
    crossing: bool,
}

/// What is known of one thing that may be selected, from the pieces of it looked at so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mark {
    Unseen = 0,
    Taken = 1,
    Left = 2,
}

/// The owner of a piece that can't be selected.
pub const NOBODY: u32 = u32::MAX;

/// Most corners a triangle has once all six planes have cut it, and one to spare.
const MOST: usize = 10;

impl Marquee {
    /// `view`: the camera's projection times its view matrix. `crossing`: what it touches counts, not only what is inside.
    pub fn new(view: DMat4, left: f64, right: f64, bottom: f64, top: f64, crossing: bool) -> Marquee {
        let planes = [
            DVec4::new(1.0, 0.0, 0.0, -left),
            DVec4::new(-1.0, 0.0, 0.0, right),
            DVec4::new(0.0, 1.0, 0.0, -bottom),
            DVec4::new(0.0, -1.0, 0.0, top),
            DVec4::new(0.0, 0.0, 1.0, 1.0),
            DVec4::new(0.0, 0.0, -1.0, 1.0),
        ];
        Marquee { view, planes, crossing }
    }

    /// Go over pieces of `N` corners each (3: triangles, 2: lines); `owners` says whose each is, as a place in `marks`.
    pub fn look<const N: usize>(&self, pieces: &[[[f32; 3]; N]], owners: &[u32], marks: &mut [Mark]) {
        // one piece settles a thing: touched, it is taken; sticking out, it is left
        let settled = if self.crossing { Mark::Taken } else { Mark::Left };
        for (piece, &owner) in pieces.iter().zip(owners) {
            let Some(mark) = marks.get_mut(owner as usize).filter(|m| **m != settled) else { continue };
            let corners = piece.map(|[x, y, z]| self.view * DVec4::new(x as f64, y as f64, z as f64, 1.0));
            let inside = |p: &DVec4| self.planes.iter().all(|plane| plane.dot(*p) >= 0.0);
            let taken = if self.crossing { corners.iter().any(inside) || self.meets(&corners) } else { corners.iter().all(inside) };
            *mark = if taken { Mark::Taken } else { Mark::Left };
        }
    }

    /// Whether any of the shape between these corners is inside.
    fn meets(&self, corners: &[DVec4]) -> bool {
        if let &[a, b] = corners {
            // the part of the line from `enter` to `exit` is left
            let (mut enter, mut exit) = (0.0f64, 1.0f64);
            return self.planes.iter().all(|plane| {
                let (a, b) = (plane.dot(a), plane.dot(b));
                if a < 0.0 {
                    enter = enter.max(a / (a - b));
                }
                if b < 0.0 {
                    exit = exit.min(a / (a - b));
                }
                (a >= 0.0 || b >= 0.0) && enter <= exit
            });
        }
        let mut shape = Shape::default();
        corners.iter().for_each(|p| shape.push(*p));
        self.planes.iter().all(|plane| {
            let Some(&last) = shape.get().last() else { return false };
            let (mut a, mut da) = (last, plane.dot(last));
            let mut cut = Shape::default();
            for &b in shape.get() {
                let db = plane.dot(b);
                if (da < 0.0) != (db < 0.0) {
                    cut.push(a + (b - a) * (da / (da - db)));
                }
                if db >= 0.0 {
                    cut.push(b);
                }
                (a, da) = (b, db);
            }
            shape = cut;
            !shape.get().is_empty()
        })
    }
}

#[derive(Default)]
struct Shape {
    corners: [DVec4; MOST],
    len: usize,
}

impl Shape {
    fn push(&mut self, p: DVec4) {
        if let Some(to) = self.corners.get_mut(self.len) {
            *to = p;
            self.len += 1;
        }
    }
    fn get(&self) -> &[DVec4] {
        self.corners.get(..self.len).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look<const N: usize>(crossing: bool, pieces: &[[[f32; 3]; N]], view: DMat4) -> Mark {
        let mut marks = [Mark::Unseen];
        Marquee::new(view, -0.2, 0.2, -0.2, 0.2, crossing).look(pieces, &vec![0; pieces.len()], &mut marks);
        marks[0]
    }

    #[test]
    fn inside_crossing_and_round_it() {
        let flat = DMat4::IDENTITY;
        let small = [[[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]]];
        assert_eq!((look(false, &small, flat), look(true, &small, flat)), (Mark::Taken, Mark::Taken));
        // no corner inside, but the rectangle is in the middle of it
        let big = [[[-0.9, -0.9, 0.0], [0.9, -0.9, 0.0], [0.0, 0.9, 0.0]]];
        assert_eq!((look(false, &big, flat), look(true, &big, flat)), (Mark::Left, Mark::Taken));
        // past the corner of it, and a line the same way
        let beside = [[[0.1, 0.5, 0.0], [0.5, 0.1, 0.0], [0.5, 0.5, 0.0]]];
        assert_eq!(look(true, &beside, flat), Mark::Left);
        assert_eq!(look(true, &[[[0.1, 0.5, 0.0], [0.5, 0.1, 0.0]]], flat), Mark::Left);
        assert_eq!(look(true, &[[[-0.9, 0.0, 0.0], [0.9, 0.0, 0.0]]], flat), Mark::Taken);
        // one piece out of many settles it
        assert_eq!(look(false, &[small[0], big[0], small[0]], flat), Mark::Left);
    }

    #[test]
    fn what_is_behind_the_eye_is_not_seen() {
        let view = DMat4::perspective_rh_gl(1.0, 1.0, 0.1, 100.0);
        assert_eq!(look(true, &[[[0.0, 0.0, 5.0], [0.1, 0.0, 5.0], [0.0, 0.1, 5.0]]], view), Mark::Left);
        // from behind it to in front, through the rectangle
        assert_eq!(look(true, &[[[0.0, 0.0, 5.0], [0.0, 0.0, -5.0]]], view), Mark::Taken);
    }

    #[test]
    fn owners_out_of_the_list_are_nobody() {
        let mut marks = [Mark::Unseen; 2];
        let t = [[[0.0, 0.0, 0.0]; 3]; 3];
        Marquee::new(DMat4::IDENTITY, -1.0, 1.0, -1.0, 1.0, true).look(&t, &[NOBODY, 1, 9], &mut marks);
        assert_eq!(marks, [Mark::Unseen, Mark::Taken]);
    }
}
