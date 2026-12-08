//! `@opImportForeign`: an uploaded CAD file's bodies brought into the context (batches 094, 095).
//!
//! A reference to an uploaded tab (Onshape's own Import feature's `blobData`: its element id) is read from the file
//! the engine has for it. FeatureScript itself reaches no uploaded CAD data, and Onshape refuses what it can give:
//! with no foreign id the input is invalid (`INVALID_INPUT`, `foreignId`, even given an imported tab's
//! `BLOB_DATA`); a foreign id with no translation behind it (a blob's data id) fails to import
//! (`PARASOLID_IMPORT_FAILED`). The importForeign feature never gets that far: its precondition wants a
//! `ForeignId` or `CADImportData`, which a plain string or map isn't.

use crate::model::{BodyType, FeatureId, Info, Model, NewBody, Origins};
use crate::values::{self, field};
use crate::{occt_error, regen_error};
use fs_interp::Value;
use fs_interp::eval::{Flow, R, error};
use occt::{Shape, Transform};
use std::rc::Rc;

pub fn import_foreign(model: &mut Model, id: FeatureId, definition: &Value) -> R<Value> {
    let blob = field(definition, "blobData");
    let element = field(blob, "elementId").as_str().map(str::to_string);
    let Some(file) = element.and_then(|e| crate::uploads::file(&e)) else {
        if field(definition, "foreignId").is_undefined() {
            let message = Value::string("INVALID_INPUT").with_tag(fs_interp::types::find("ErrorStringEnum"));
            return Err(Flow::Throw(values::map(vec![
                ("message", message),
                ("faultyParameters", Value::array(vec![Value::string("foreignId")])),
            ])));
        }
        return Err(regen_error("PARASOLID_IMPORT_FAILED"));
    };
    // The file's y up: its y is the world's z, its z the world's -y. Then its units given over.
    let scale = match field(definition, "scale") {
        v if v.is_undefined() => 1.0,
        v => v.as_number().ok_or_else(|| error("@opImportForeign: scale must be a number"))?,
    };
    let y_up = values::opt_bool(definition, "yAxisIsUp")?.unwrap_or(false);
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl")) {
        return import_mesh(model, id, &file, scale, y_up);
    }
    // An assembly's parts are put where the assembly has them when the import flattens it, as an upload "to Part
    // Studios only" does. Unflattened, Onshape gives each part a Part Studio of its own, in the part's own
    // coordinates; here they all come in that way, each once.
    let flatten = values::opt_bool(definition, "flatten")?.unwrap_or(false);
    let parts = occt::read_step(&file.to_string_lossy(), flatten).map_err(occt_error)?;
    if parts.is_empty() {
        return Err(regen_error("PARASOLID_IMPORT_FAILED"));
    }
    let s = scale;
    let transform = if y_up {
        Transform { m: [s, 0.0, 0.0, 0.0, 0.0, 0.0, -s, 0.0, 0.0, s, 0.0, 0.0] }
    } else {
        Transform { m: [s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0] }
    };
    let identity = scale == 1.0 && !y_up;
    let info = Info::new(id);
    let mut added = Vec::new();
    for (name, shape) in parts {
        let shape: Shape =
            if identity { shape } else { occt::transform(&shape, &transform).map_err(occt_error)?.shape() };
        let mut new = NewBody::new(shape.clone(), BodyType::of(&shape), info.clone());
        if !name.is_empty() {
            Rc::make_mut(&mut new.properties).insert("NAME".into(), Value::string(name));
        }
        let b = model.add_body(new, &Origins::default(), &info, &|_| None);
        added.push(b);
    }
    if values::opt_bool(definition, "createComposite")?.unwrap_or(false) {
        let shapes: Vec<Shape> = added.iter().map(|&b| model.bodies[b].shape.clone()).collect();
        let members: Rc<[crate::model::Tid]> = added.iter().map(|&b| model.bodies[b].tid).collect();
        let mut new = NewBody::new(occt::compound(&shapes), BodyType::Composite, info.clone());
        // Closed: its parts aren't parts of their own, so a derive of them finds none (batch 096 c003, c005).
        new.composite = Some((members, true));
        if let Some(name) = field(definition, "compositeName").as_str() {
            Rc::make_mut(&mut new.properties).insert("NAME".into(), Value::string(name));
        }
        model.add_body(new, &Origins::default(), &info, &|_| None);
    }
    Ok(Value::UNDEFINED)
}

/// An uploaded STL: one mesh body, its triangles as the file has them and no surfaces. A mesh every edge of which
/// two triangles share is a solid, any other a sheet. The file's numbers are taken as millimetres (an STL names no
/// unit). The body has a face for each connected piece of the mesh, and no edges or vertices.
///
/// The PAPR enclosure (asib/papr-enclosure-featurescript) derives a scan of its battery, 208 056 triangles, and
/// moves it into place. Onshape has that body as a solid of seven faces, the scan's seven pieces, with no edges or
/// vertices. No fixture has Onshape import a mesh, so nothing else here is checked against it.
fn import_mesh(model: &mut Model, id: FeatureId, file: &std::path::Path, scale: f64, y_up: bool) -> R<Value> {
    let bytes = std::fs::read(file).map_err(|_| regen_error("CANNOT_IMPORT_MESH"))?;
    let corners = stl_corners(&bytes).ok_or_else(|| regen_error("CANNOT_IMPORT_MESH"))?;
    // Triangles that share a corner share a node: the corners with the same coordinates are one.
    let mut index: std::collections::HashMap<[u32; 3], u32> = Default::default();
    let mut nodes = Vec::new();
    let mut triangles = Vec::new();
    let s = scale * 1e-3;
    for corner in corners.chunks_exact(3) {
        let mut triangle = [0u32; 3];
        for (k, p) in corner.iter().enumerate() {
            triangle[k] = *index.entry(p.map(f32::to_bits)).or_insert_with(|| {
                let (x, y, z) = (f64::from(p[0]) * s, f64::from(p[1]) * s, f64::from(p[2]) * s);
                nodes.push(if y_up { occt::Vec3::new(x, -z, y) } else { occt::Vec3::new(x, y, z) });
                (nodes.len() - 1) as u32
            });
        }
        // A triangle with two corners in one place has no area.
        if triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[2] != triangle[0] {
            triangles.push(triangle);
        }
    }
    if triangles.is_empty() {
        return Err(regen_error("CANNOT_IMPORT_MESH"));
    }
    let mut uses: std::collections::HashMap<(u32, u32), u32> = Default::default();
    for t in &triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *uses.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let closed = uses.values().all(|&n| n == 2);
    // The pieces: triangles joined through shared nodes, in the order the file first comes to each.
    let mut group: Vec<u32> = (0..nodes.len() as u32).collect();
    fn first(group: &mut [u32], mut n: u32) -> u32 {
        while group[n as usize] != n {
            group[n as usize] = group[group[n as usize] as usize];
            n = group[n as usize];
        }
        n
    }
    for t in &triangles {
        let a = first(&mut group, t[0]);
        for &other in &t[1..] {
            let b = first(&mut group, other);
            group[b as usize] = a;
        }
    }
    let mut piece_of: std::collections::HashMap<u32, usize> = Default::default();
    let mut local: Vec<u32> = vec![u32::MAX; nodes.len()];
    let mut pieces: Vec<(Vec<occt::Vec3>, Vec<[u32; 3]>)> = Vec::new();
    for t in &triangles {
        let root = first(&mut group, t[0]);
        let next = pieces.len();
        let piece = *piece_of.entry(root).or_insert(next);
        if piece == pieces.len() {
            pieces.push(Default::default());
        }
        let (piece_nodes, piece_triangles) = &mut pieces[piece];
        piece_triangles.push(t.map(|n| {
            if local[n as usize] == u32::MAX {
                local[n as usize] = piece_nodes.len() as u32;
                piece_nodes.push(nodes[n as usize]);
            }
            local[n as usize]
        }));
    }
    let shape = occt::mesh_body(&pieces, closed).map_err(occt_error)?;
    let info = Info::new(id);
    let new = NewBody::new(shape.clone(), BodyType::of(&shape), info.clone());
    model.add_body(new, &Origins::default(), &info, &|_| None);
    Ok(Value::UNDEFINED)
}

/// An STL file's triangles, three corners each: binary (80 bytes of heading, a count, then 50 bytes a triangle) or
/// text ("vertex x y z" lines).
fn stl_corners(bytes: &[u8]) -> Option<Vec<[f32; 3]>> {
    let count = bytes.get(80..84).map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize);
    if let Some(count) = count.filter(|&n| bytes.len() == 84 + 50 * n) {
        let mut corners = Vec::with_capacity(3 * count);
        for triangle in bytes[84..].chunks_exact(50) {
            for corner in triangle[12..48].chunks_exact(12) {
                let number = |at: usize| {
                    f32::from_le_bytes([corner[at], corner[at + 1], corner[at + 2], corner[at + 3]])
                };
                corners.push([number(0), number(4), number(8)]);
            }
        }
        return Some(corners);
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut corners = Vec::new();
    let mut words = text.split_ascii_whitespace();
    while let Some(word) = words.next() {
        if word == "vertex" {
            let mut number = || words.next()?.parse::<f32>().ok();
            corners.push([number()?, number()?, number()?]);
        }
    }
    (!corners.is_empty() && corners.len() % 3 == 0).then_some(corners)
}
