//! The small shapes that project data is made of: points, boxes and ids.

use crate::{Area, Pos, Result, Tag, fail, legal};

pub use crate::parts::{is_uid, new_uid};

/// `{X, Y, Z}`, in capital letters unlike Minecraft's own data.
pub fn point(p: Pos) -> Tag {
    Tag::map([("X", p.x.into()), ("Y", p.y.into()), ("Z", p.z.into())])
}
pub fn read_point(t: Option<&Tag>) -> Result<Pos> {
    let axis = |k| t.and_then(|t| t.get(k));
    let (Some(Tag::Int(x)), Some(Tag::Int(y)), Some(Tag::Int(z))) = (axis("X"), axis("Y"), axis("Z")) else {
        fail!("Invalid project coordinate");
    };
    let p = Pos::new(*x, *y, *z);
    if !legal(p) {
        fail!("Project coordinate outside limits");
    }
    Ok(p)
}
/// `{Min, Max}`, both cells included.
pub fn area(a: Area) -> Tag {
    Tag::map([("Min", point(a.lo)), ("Max", point(a.hi))])
}
pub fn read_area(t: Option<&Tag>) -> Result<Area> {
    let corner = |k| read_point(t.and_then(|t| t.get(k)));
    Ok(Area::new(corner("Min")?, corner("Max")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_and_boxes() {
        let a = Area::new(Pos::new(-3, 60, 7), Pos::new(4, 61, 9));
        assert_eq!(read_area(Some(&area(a))).unwrap(), a);
        let swapped = Tag::map([("Min", point(a.hi)), ("Max", point(a.lo))]);
        assert_eq!(read_area(Some(&swapped)).unwrap(), a);
        let mut p = point(Pos::ONE);
        p.set("Y", 1i64);
        assert_eq!(read_point(Some(&p)).unwrap_err().0, "Invalid project coordinate");
        assert_eq!(read_point(None).unwrap_err().0, "Invalid project coordinate");
        p.set("Y", crate::LIMIT + 1);
        assert_eq!(read_point(Some(&p)).unwrap_err().0, "Project coordinate outside limits");
        assert!(is_uid(&new_uid()) && !is_uid("roof"));
    }
}
