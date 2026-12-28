//! Taps: a branch duct joined to its main's side, the main whole, as Revit's Tap preference and a sheet-metal shop make them.
//! A tap is a collar on the main's face, a rectangular one with a shoe at 45° on the side the main comes from. One branch
//! gets one tap; a duct through a bigger one gets one on each side.

use super::*;

/// A tap where end `me` meets run `host` along its length: a collar from the host's side out to where the branch is cut back
/// to. The host isn't changed. Refused where the branch is taller than the host's side, or too near its ends.
pub(super) fn tap(s: &mut Session, category: Category, host: Id, me: &End) -> Result<Id, String> {
    let m = &s.model;
    let g = m.elements.get(host).and_then(|e| m.run_geom(e)).ok_or_else(|| format!("there's no run {host}"))?;
    let l = g.length();
    let x = mul(sub(g.b, g.a), 1.0 / l);
    let z = unit(cross(x, me.away)).ok_or_else(|| format!("{}: it runs along {host}", me.id))?;
    let y = cross(z, x);
    let (co, sn) = (dot(x, me.away), dot(y, me.away));
    let angle = (sn.atan2(co).to_degrees() * 100.0).round() / 100.0;
    if !(30.0..=150.0).contains(&angle) {
        return Err(format!("{}: it meets {host} at {angle:.0}°, too near along it for a tap", me.id));
    }
    let (main, bs) = (ends(host, &g)[0].section(z), me.section(z));
    let w = sub(me.point, g.a);
    let (wx, wy, dz) = (dot(w, x), dot(w, y), dot(w, z));
    let dz = if dz.abs() < 0.05 { 0.0 } else { (dz * 100.0).round() / 100.0 };
    // How high up the host's side it reaches, and where that side is there.
    let high = dz.abs() + bs.q / 2.0;
    let side = main.p / 2.0;
    let face = if main.round { (side * side - high * high).max(0.0).sqrt() } else { side };
    if high > if main.round { 0.9 * side } else { main.q / 2.0 + JOINT } {
        return Err(format!("{}: {} is too tall for the side of {host} ({})", me.id, bs.label(), main.label()));
    }
    let along = wx - wy * co / sn;
    let half = bs.p / 2.0 / sn;
    if along - half < JOINT || along + half > l - JOINT {
        return Err(format!("{}: it meets {host} too near its end for a tap", me.id));
    }
    let square = co.abs() < 0.02;
    let shoe = (bs.p / 2.0).min(150.0);
    let shoe = if square && !bs.round && !main.round && along - half - shoe > JOINT { shoe } else { 0.0 };
    let out = if shoe > 0.0 { side + shoe + 50.0 } else { side / sn + half * co.abs() + 75.0 };
    let out = (out * 100.0).round() / 100.0;
    // The branch from the host's centre line to its other end.
    if me.length + wy / sn - out < JOINT {
        return Err(format!("{}: too short where it meets {host} for a tap", me.id));
    }
    let flipped = axes(x, z).2;
    let up = if flipped { -dz } else { dz };
    let mut name = format!("{} Tap {} - {} × {}°", word(category), main.label(), bs.label(), num(angle));
    if shoe == 0.0 && !bs.round {
        name += " straight";
    }
    if up != 0.0 {
        name = format!("{name} {}{}", if up > 0.0 { "+" } else { "" }, num(up));
    }
    let r = angle.to_radians();
    let ports = [([out * r.cos(), out * r.sin(), up], [r.cos(), r.sin(), 0.0], bs)];
    let sizes = sizes_of(&main, &bs);
    let mat = material(s, host);
    family(s, &name, category, "tee", mesh(bs, angle, face, shoe, out, up), &mat, &sizes, &ports)?;
    let centre = add(g.a, mul(x, along));
    let made = put(s, &name, host, centre, x, z)?;
    let end = add(add(centre, mul(z, dz)), mul(me.away, out));
    crate::run_props::put_end(s.model_mut(), me.id, me.at_end, end);
    Ok(made)
}

/// A tap in its own axes: its main along x, whose side is at `face` along y, and its branch, of section `b`, toward `angle`
/// degrees off x and `up` over the main's middle, ending `out` from the main's centre line. Its shoe widens it by `shoe` at
/// the face on the side the main comes from.
fn mesh(b: Section, angle: f64, face: f64, shoe: f64, out: f64, up: f64) -> Vec<[P3; 3]> {
    let r = angle.to_radians();
    let (d, u) = ([r.cos(), r.sin(), 0.0], [-r.sin(), r.cos(), 0.0]);
    let n = sides(&b, &b);
    let ring = |c: P3| -> Vec<P3> { (0..n).map(|i| b.point(i, n, add(c, [0.0, 0.0, up]), u, [0.0, 0.0, 1.0])).collect() };
    // Slid along the branch onto the main's face.
    let mut base: Vec<P3> = ring([0.0; 3]).into_iter().map(|p| add(p, mul(d, (face - p[1]) / r.sin()))).collect();
    let mut rings = Vec::new();
    if shoe > 0.0 {
        for p in base.iter_mut().filter(|p| p[0] < 0.0) {
            p[0] -= shoe;
        }
        rings.push(base);
        rings.push(ring(mul(d, face + shoe)));
    } else {
        rings.push(base);
    }
    rings.push(ring(mul(d, out)));
    skin(&rings)
}

/// Where runs `a` and `b` cross (each with how far along it), the smaller split there and a tap on each side of the bigger,
/// which stays whole: the taps, the smaller one's part past the bigger, and which is the smaller. None where neither is
/// smaller or a tap doesn't fit, the runs as they were.
pub(super) fn through(s: &mut Session, category: Category, a: (Id, f64), b: (Id, f64)) -> Option<(Vec<Id>, Id, Id)> {
    let area = |id: Id| end_of(&s.model, id, false).map(|e| e.size().0 * e.size().1);
    let (sa, sb) = (area(a.0)?, area(b.0)?);
    if (sa - sb).abs() < 1.0 {
        return None;
    }
    let (main, (br, at)) = if sa > sb { (a.0, b) } else { (b.0, a) };
    let l = end_of(&s.model, br, false)?.length;
    let kept = s.model.elements.get(br).cloned()?;
    let rest = split(s.model_mut(), br, at / l)?;
    let mut taps = Vec::new();
    for (id, at_end) in [(br, true), (rest, false)] {
        if let Some(f) = end_of(&s.model, id, at_end).and_then(|e| tap(s, category, main, &e).ok()) {
            taps.push(f);
        }
    }
    if taps.len() == 2 {
        return Some((taps, rest, br));
    }
    let m = s.model_mut();
    for id in taps.into_iter().chain([rest]) {
        m.elements.remove(id);
    }
    m.elements.insert(br, kept);
    None
}

/// Whether family `name` is a tap.
pub(super) fn is_tap(name: &str) -> bool {
    made_here(name) && name.contains(" Tap ")
}

/// Where component `c` stands, in the model.
pub(super) fn origin(m: &crate::model::Model, c: &Component) -> P3 {
    [c.at.0, c.at.1, m.elevation(c.level) + c.offset]
}

/// Whether point `p` is on the centre line of `g`, between its ends.
pub(super) fn on_line(g: &crate::runs::Geom, p: P3) -> bool {
    let l = g.length();
    let d = mul(sub(g.b, g.a), 1.0 / l.max(1e-9));
    let w = sub(p, g.a);
    let along = dot(w, d);
    along >= -JOINT && along <= l + JOINT && len(sub(w, mul(d, along))) <= JOINT
}

/// The taps on run `id`'s side.
pub(super) fn taps_on(m: &crate::model::Model, id: Id) -> Vec<Id> {
    let Some(e) = m.elements.get(id).filter(|e| e.category() == "duct") else { return Vec::new() };
    let (Some(g), Some(r)) = (m.run_geom(e), e.run()) else { return Vec::new() };
    let mid = P2((g.a[0] + g.b[0]) / 2.0, (g.a[1] + g.b[1]) / 2.0);
    m.lookup()
        .components_near(r.level, mid, g.length() / 2.0 + JOINT)
        .into_iter()
        .filter(|f| matches!(m.elements.get(*f), Some(Element::Component(c)) if is_tap(&c.family) && on_line(&g, origin(m, c))))
        .collect()
}

/// The run tap `id` is on the side of.
pub(super) fn main_of(m: &crate::model::Model, id: Id) -> Option<&crate::model::Run> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return None };
    is_tap(&c.family).then_some(())?;
    let at = origin(m, c);
    let (main, _) = runs(m, "duct", at).into_iter().find(|(_, g)| on_line(g, at))?;
    m.elements.get(main)?.run()
}
