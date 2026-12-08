//! `@opSplitPart`: splitting bodies with a plane, a face or a sheet.

use super::owner_bodies;
use crate::model::{EntityType, FeatureId, Info, Model, NewBody, Origins};
use crate::values::{self, field};
use crate::{occt_error, query};
use fs_interp::Value;
use fs_interp::eval::{R, error};
use occt::{Box3, Frame, Shape, ShapeKind, SurfaceType, Vec3};

/// A planar face on `frame`'s plane big enough to cut right through `bounds`: a stand-in for the infinite plane.
fn plane_through(frame: Frame, bounds: &Box3) -> R<Shape> {
    let centre = values::scale(values::add(bounds.min, bounds.max), 0.5);
    let size = values::norm(values::sub(bounds.max, bounds.min)) * 4.0 + 1.0;
    let offset = values::dot(values::sub(centre, frame.origin), frame.normal);
    let origin = values::sub(centre, values::scale(frame.normal, offset));
    occt::plane_face(Frame { origin, ..frame }, -size, size, -size, size).map_err(occt_error)
}

fn union_box(boxes: impl Iterator<Item = Box3>) -> Option<Box3> {
    boxes.filter(|b| !b.empty).reduce(|a, b| Box3 {
        min: Vec3::new(a.min.x.min(b.min.x), a.min.y.min(b.min.y), a.min.z.min(b.min.z)),
        max: Vec3::new(a.max.x.max(b.max.x), a.max.y.max(b.max.y), a.max.z.max(b.max.z)),
        empty: false,
    })
}

pub fn split_part(model: &mut Model, id: FeatureId, definition: &Value) -> R<Value> {
    let targets = owner_bodies(model, field(definition, "targets"))?;
    let keep_tools = values::opt_bool(definition, "keepTools")?.unwrap_or(false);
    let use_trimmed = values::opt_bool(definition, "useTrimmed")?.unwrap_or(false);
    let keep = field(definition, "keepType").as_str().unwrap_or("KEEP_ALL").to_string();
    let bounds = union_box(targets.iter().filter_map(|&b| model.bodies[b].shape.bounding_box(false).ok()))
        .ok_or_else(|| error("@opSplitPart: nothing to split"))?;

    // The tool: a plane, one face (extended to its plane if planar, unless trimmed), or sheet bodies.
    let tool = field(definition, "tool");
    let mut delete_tools = Vec::new();
    let (tools, plane): (Vec<Shape>, Option<Frame>) = if tool.get("normal").is_some() {
        let frame = values::plane(tool, "opSplitPart tool")?;
        (vec![plane_through(frame, &bounds)?], Some(frame))
    } else {
        let found = query::evaluate(model, tool)?;
        let faces: Vec<_> = found.iter().filter(|r| r.kind == EntityType::Face).collect();
        if faces.len() == 1 && found.len() == 1 {
            let face = model.shape(*faces[0]).clone();
            match face.surface_type().ok() {
                Some(SurfaceType::Plane) => {
                    let frame = face.face_plane().map_err(occt_error)?;
                    let shape = if use_trimmed { face } else { plane_through(frame, &bounds)? };
                    (vec![shape], Some(frame))
                }
                _ => (vec![face], None),
            }
        } else {
            let bodies = owner_bodies(model, tool)?;
            if !keep_tools {
                delete_tools = bodies.iter().copied().filter(|b| !model.bodies[*b].construction).collect();
            }
            let shapes: Vec<Shape> = bodies.iter().map(|&b| model.bodies[b].shape.clone()).collect();
            let plane = match shapes.as_slice() {
                [one] if one.sub_shapes(ShapeKind::Face).len() == 1 => {
                    one.sub_shapes(ShapeKind::Face)[0].face_plane().ok()
                }
                _ => None,
            };
            (shapes, plane)
        }
    };
    if keep != "KEEP_ALL" && plane.is_none() {
        return Err(error("@opSplitPart: keeping one side needs a planar tool for now"));
    }

    let default = Info::new(id);
    let mut results = Vec::new();
    for &t in &targets {
        let body = model.bodies[t].clone();
        let op = occt::split(std::slice::from_ref(&body.shape), &tools).map_err(occt_error)?;
        let origins = std::rc::Rc::new(Origins::of_operation(&op, &[&body]));
        // The pieces of faces the tool cut in two: `qSplitBy` finds them by side (std drafts each half of a
        // symmetric extrude's sides so, batch 126 c008).
        let cut_faces: Vec<Shape> = body
            .faces
            .iter()
            .map(|f| op.modified(&f.shape))
            .filter(|images| images.len() >= 2)
            .flatten()
            .collect();
        let kind = match body.body_type {
            crate::model::BodyType::Solid => ShapeKind::Solid,
            crate::model::BodyType::Sheet => ShapeKind::Face,
            crate::model::BodyType::Wire => ShapeKind::Edge,
            _ => continue,
        };
        // The pieces kept, with the side of the tool each is on, for qSplitBy (in front: along the tool's normal).
        let mut kept: Vec<(Shape, Option<bool>)> = Vec::new();
        for piece in op.shape().sub_shapes(kind) {
            let mut back = None;
            if let Some(frame) = plane {
                let centre = piece.centroid().map_err(occt_error)?;
                let front = values::dot(values::sub(centre, frame.origin), frame.normal) > 0.0;
                if (keep == "KEEP_FRONT" && !front) || (keep == "KEEP_BACK" && front) {
                    continue;
                }
                back = Some(!front);
            }
            kept.push((piece, back));
        }
        // A solid split in pieces is as one a boolean cut apart: the pieces come after the bodies there are, in
        // Onshape's order, the first still the body. A solid left in one piece (the other side not kept) keeps
        // its place, as a body a cut only trims does. Sheets and wires are taken face by face and edge by edge,
        // as before: the first keeps the body's id and place.
        let apart = kind == ShapeKind::Solid && kept.len() > 1;
        let ordered = if apart {
            let images = |face: &Shape| op.modified(face);
            super::pieces_in_order(&body, kept.iter().map(|(piece, _)| piece.clone()).collect(), &images)
        } else {
            kept.iter().map(|(piece, _)| piece.clone()).collect()
        };
        for (n, piece) in ordered.into_iter().enumerate() {
            let back = kept.iter().find(|(other, _)| other.is_same(&piece)).and_then(|(_, back)| *back);
            let tid = (n == 0).then_some(body.tid);
            let placed = (!apart && n == 0).then_some(body.placed);
            // A solid's piece split off is to join the composite parts the solid is in.
            let of = (apart && n > 0).then_some(body.tid);
            results.push((NewBody { tid, placed, ..NewBody::replacing(&body, piece) }, origins.clone(), back, cut_faces.clone(), of));
        }
    }
    let mut remove = targets.clone();
    remove.extend(delete_tools);
    model.remove_bodies(&remove);
    let mut sides = Vec::new();
    let mut split_off = Vec::new();
    for (new, origins, back, cut_faces, of) in results {
        let b = model.add_body(new, &origins, &default, &|_| None);
        if let Some(body) = of {
            split_off.push((body, model.bodies[b].tid));
        }
        if let Some(back) = back {
            sides.push((default.created_by.clone(), model.bodies[b].tid, back));
            for face in &model.bodies[b].faces {
                if cut_faces.iter().any(|c| c.is_same(&face.shape)) {
                    sides.push((default.created_by.clone(), face.tid, back));
                }
            }
        }
    }
    std::rc::Rc::make_mut(&mut model.splits).extend(sides);
    super::join_composites(model, &split_off);
    Ok(Value::UNDEFINED)
}

/// `@opSplitFace`: splits faces where tools cross them, leaving the rest of their bodies as they are. Edge tools
/// are swept along the projection direction (for faces of planes, their normal by default) into cutting sheets;
/// plane tools are infinite. Returns the edges the split made (`splittingEdges`).
/// `@opSplitEdges` at parameters: each edge split at the points its own array of parameters gives (by arc length
/// unless `arcLengthParameterization` is false), by splitting its body with vertices there.
pub fn split_edges(model: &mut Model, id: FeatureId, definition: &Value) -> R<Value> {
    if !field(definition, "splittingSurface").is_undefined() {
        return Err(error("@opSplitEdges: splitting by a surface isn't supported yet"));
    }
    let edges: Vec<crate::model::EntityRef> = query::evaluate(model, field(definition, "edges"))?
        .into_iter()
        .filter(|r| r.kind == EntityType::Edge)
        .collect();
    if edges.is_empty() {
        return Err(crate::regen_error("SPLIT_EDGE_SELECT_EDGES"));
    }
    let parameters = field(definition, "parameters")
        .as_array()
        .ok_or_else(|| error("@opSplitEdges: parameters must be an array of arrays"))?
        .clone();
    let arc_length = values::opt_bool(definition, "arcLengthParameterization")?.unwrap_or(true);
    let mut by_body: Vec<(usize, Vec<Shape>)> = Vec::new();
    let mut split_tids = Vec::new();
    for (i, r) in edges.iter().enumerate() {
        let Some(list) = parameters.get(i) else { break };
        let ts = values::numbers(list, "opSplitEdges parameters")?;
        let edge = model.shape(*r).clone();
        let length = edge.length().map_err(occt_error)?;
        for t in ts {
            if !(-1e-12..=1.0 + 1e-12).contains(&t) {
                return Err(crate::regen_error("SPLIT_EDGE_PARAMETER_BOUND"));
            }
            // At an end there's nothing to split.
            if t * length < 1e-8 || (1.0 - t) * length < 1e-8 {
                continue;
            }
            let point = edge.edge_tangent(t, arc_length).map_err(occt_error)?.origin;
            split_tids.push(model.tid(*r));
            let vertex = occt::vertex(point).map_err(occt_error)?;
            match by_body.iter_mut().find(|(b, _)| *b == r.body) {
                Some((_, vertices)) => vertices.push(vertex),
                None => by_body.push((r.body, vec![vertex])),
            }
        }
    }
    let mut results = Vec::new();
    for (b, vertices) in by_body {
        let op = occt::split(std::slice::from_ref(&model.bodies[b].shape), &vertices)
            .map_err(|_| crate::regen_error("SPLIT_EDGE_FAILED"))?;
        results.push((b, op));
    }
    super::replace_bodies(model, &id, results);
    // The pieces of each split edge, for `qSplitBy` (std finds the piece a partial flange goes on by a point on it).
    let mut pieces = Vec::new();
    for r in model.everything(Some(EntityType::Edge)) {
        let entity = model.entity(r).expect("an edge");
        if split_tids.contains(&entity.tid) || entity.ancestry.identity.iter().any(|t| split_tids.contains(t)) {
            pieces.push((id.clone(), entity.tid, false));
        }
    }
    std::rc::Rc::make_mut(&mut model.splits).extend(pieces);
    Ok(Value::UNDEFINED)
}

pub fn split_face(model: &mut Model, id: FeatureId, definition: &Value, tags: &values::Tags) -> R<Value> {
    let groups = super::by_body(model, field(definition, "faceTargets"), EntityType::Face)?;
    if groups.is_empty() {
        return Err(crate::regen_error("SPLIT_FACE_SELECT_TARGETS"));
    }
    let optional = |key: &str| -> R<Vec<crate::model::EntityRef>> {
        match field(definition, key) {
            v if v.is_undefined() => Ok(Vec::new()),
            v => query::evaluate(model, v),
        }
    };
    let bounds = union_box(model.bodies.iter().filter_map(|b| b.shape.bounding_box(false).ok()))
        .ok_or_else(|| error("@opSplitFace: nothing to split"))?;
    let reach = values::norm(values::sub(bounds.max, bounds.min)) * 2.0 + 1.0;
    let direction = match field(definition, "direction") {
        v if v.is_undefined() => None,
        v => Some(values::normalize(values::vec3(v, "opSplitFace direction")?).ok_or_else(|| error("zero direction"))?),
    };
    let mut tools: Vec<Shape> = Vec::new();
    let mut projected_normal = false;
    // The tool edges as Onshape's run: the edges projected from them run the same way.
    let mut tool_edges: Vec<Shape> = Vec::new();
    for r in optional("edgeTools")? {
        let edge = model.shape(r).clone();
        tool_edges.push(super::onshape_edge(model, r));
        let d = match direction {
            Some(d) => d,
            // Normal to the target: the target's plane normal; onto curved targets, each point of the edge to the
            // nearest point on them, a sheet along their normals through those points splitting them.
            None => match groups.iter().flat_map(|(_, faces)| faces.iter()).find_map(|f| f.face_plane().ok()) {
                Some(plane) => plane.normal,
                None => {
                    let targets: Vec<Shape> = groups.iter().flat_map(|(_, faces)| faces.iter().cloned()).collect();
                    let projected = occt::normal_projection_sheets(std::slice::from_ref(&edge), &targets, 1e-3)
                        .map_err(|_| crate::regen_error("SPLIT_FACE_FAILED"))?;
                    tools.extend(projected);
                    projected_normal = true;
                    continue;
                }
            },
        };
        let back = occt::transform(&edge, &super::translation(values::scale(d, -reach))).map_err(occt_error)?.shape();
        tools.push(occt::prism(&back, values::scale(d, 2.0 * reach)).map_err(occt_error)?.shape());
    }
    for r in optional("planeTools")? {
        let plane = model.shape(r).face_plane().map_err(|_| crate::regen_error("SPLIT_FACE_FAILED"))?;
        tools.push(plane_through(plane, &bounds)?);
    }
    // Tool faces, with their transient ids: the new edges they make are tracked back to them.
    let mut tool_faces: Vec<(crate::model::Tid, Shape)> = Vec::new();
    for r in optional("faceTools")? {
        tools.push(model.shape(r).clone());
        if r.kind == EntityType::Face {
            tool_faces.push((model.tid(r), model.shape(r).clone()));
        }
    }
    let body_tools = optional("bodyTools")?;
    for r in &body_tools {
        tools.push(model.bodies[r.body].shape.clone());
    }
    if tools.is_empty() {
        return Err(crate::regen_error("SPLIT_FACE_SELECT_TOOLS"));
    }
    // The targets' seams: pieces of a face cut across one are one face again afterwards, as Onshape's (which has no
    // seams): a circle projected onto a cylinder's side across its seam (batch 133 c001).
    let seams: Vec<Shape> = groups
        .iter()
        .flat_map(|(_, faces)| faces.iter())
        .flat_map(|f| f.sub_shapes(ShapeKind::Edge).into_iter().filter(|e| f.is_seam(e)).collect::<Vec<_>>())
        .collect();
    let mut groups = groups;
    // With mutual imprint and only body tools, the tools' faces are split by the targets' bodies too.
    let mutual = values::opt_bool(definition, "mutualImprint")?.unwrap_or(false);
    let mut tool_groups: Vec<(usize, Vec<Shape>, Vec<Shape>)> = Vec::new();
    if mutual && !body_tools.is_empty() && tools.len() == body_tools.len() {
        let target_shapes: Vec<Shape> = groups.iter().map(|(b, _)| model.bodies[*b].shape.clone()).collect();
        let mut seen = Vec::new();
        for r in &body_tools {
            if seen.contains(&r.body) || groups.iter().any(|(b, _)| *b == r.body) {
                continue;
            }
            seen.push(r.body);
            let faces: Vec<Shape> = model.bodies[r.body].faces.iter().map(|f| f.shape.clone()).collect();
            if !faces.is_empty() {
                tool_groups.push((r.body, faces, target_shapes.clone()));
            }
        }
    }
    let mut results = Vec::new();
    let mut split_tids = Vec::new();
    // The faces split, by transient id, and the tools to tell their pieces' sides by.
    let mut sided: Vec<(Vec<crate::model::Tid>, Vec<Shape>)> = Vec::new();
    let face_tids = |model: &Model, b: usize, faces: &[Shape]| -> Vec<crate::model::Tid> {
        model.bodies[b].faces.iter().filter(|f| faces.iter().any(|g| g.is_same(&f.shape))).map(|f| f.tid).collect()
    };
    for (b, faces, cutters) in tool_groups {
        if let Ok(op) = occt::split_faces(&model.bodies[b].shape, &faces, &cutters) {
            split_tids.push(model.bodies[b].tid);
            sided.push((face_tids(model, b, &faces), cutters));
            results.push((b, op));
        }
    }
    for (b, faces) in groups.drain(..) {
        let op = occt::split_faces(&model.bodies[b].shape, &faces, &tools)
            .map_err(|_| crate::regen_error("SPLIT_FACE_FAILED"))?;
        split_tids.push(model.bodies[b].tid);
        sided.push((face_tids(model, b, &faces), tools.clone()));
        results.push((b, op));
    }
    super::replace_bodies(model, &id, results);
    if !seams.is_empty() {
        let on_seam = |e: &Shape| {
            e.edge_tangent(0.5, false).is_ok_and(|a| {
                occt::vertex(a.origin).is_ok_and(|v| seams.iter().any(|s| v.distance(s).is_ok_and(|d| d.distance < 1e-7)))
            })
        };
        let mut merged = Vec::new();
        for tid in &split_tids {
            let Some(b) = model.bodies.iter().position(|body| body.tid == *tid) else { continue };
            let shape = model.bodies[b].shape.clone();
            let removable: Vec<Shape> = shape
                .sub_shapes(ShapeKind::Edge)
                .into_iter()
                .filter(|e| shape.ancestors(e, ShapeKind::Face).len() == 2 && on_seam(e))
                .collect();
            if !removable.is_empty() {
                merged.push((b, occt::merge_faces_across_fused(&shape, &removable).map_err(occt_error)?));
            }
        }
        if !merged.is_empty() {
            super::replace_bodies(model, &id, merged);
        }
    }
    // Projected onto curved targets, edges on lines and circles are lines and circles, as Onshape's: a rectangle's
    // sides up a cylinder and round it (batch 138 c005).
    if projected_normal {
        let mut canonical = Vec::new();
        for tid in &split_tids {
            let Some(b) = model.bodies.iter().position(|body| body.tid == *tid) else { continue };
            canonical.push((b, occt::canonical_edges(&model.bodies[b].shape).map_err(occt_error)?));
        }
        super::replace_bodies(model, &id, canonical);
        // The split's edges run as the tool edges they were projected from run (batch 150 c001: a rectangle's sides,
        // all drawn rising, up a cylinder and round it; std's frame orients its segments from them, batch 138 c005).
        for tid in &split_tids {
            let Some(b) = model.bodies.iter().position(|body| body.tid == *tid) else { continue };
            let body = &model.bodies[b];
            let mut senses = Vec::new();
            for edge in body.edges.iter().filter(|e| e.info.is_created_by(&id)) {
                let Ok(mid) = edge.shape.edge_tangent(0.5, false) else { continue };
                let Ok(point) = occt::vertex(mid.origin) else { continue };
                let nearest = tool_edges
                    .iter()
                    .enumerate()
                    .filter_map(|(k, t)| point.distance(t).ok().map(|d| (d.distance, d.b, t, k)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, at, tool, k)) = nearest else { continue };
                let Ok(along) = tool.edge_fraction(at, false).and_then(|f| tool.edge_tangent(f, false)) else { continue };
                let d = if values::dot(mid.direction, along.direction) < 0.0 {
                    values::scale(mid.direction, -1.0)
                } else {
                    mid.direction
                };
                senses.push((edge.shape.clone(), (mid.origin, d), k));
            }
            model.update_body(b, |body| {
                for (shape, sense, _) in &senses {
                    if let Some(e) = body.edges.iter_mut().find(|e| e.shape.is_same(shape)) {
                        e.info = std::rc::Rc::new(crate::model::Info { sense: Some(*sense), ..(*e.info).clone() });
                    }
                }
                // And they come in the order of the tool edges they came from (batch 150 c001: a rectangle's left,
                // right, top and bottom sides, as `skRectangle` makes them), in the places they had among the body's.
                let tool_of = |e: &crate::model::Entity| senses.iter().find(|(s, _, _)| s.is_same(&e.shape)).map(|(_, _, k)| *k);
                let places: Vec<usize> = (0..body.edges.len()).filter(|&i| tool_of(&body.edges[i]).is_some()).collect();
                let mut moved: Vec<crate::model::Entity> = places.iter().map(|&i| body.edges[i].clone()).collect();
                moved.sort_by_key(|e| tool_of(e).unwrap_or(usize::MAX));
                for (&i, e) in places.iter().zip(moved) {
                    body.edges[i] = e;
                }
            });
        }
    }
    // Which side of the tools each piece of a split face is on. Faces the tools didn't cut aren't split: jogs
    // split their faces up front and then expect the bends' own splits to split nothing (batch 013).
    let mut sides = Vec::new();
    for (tids, cutters) in &sided {
        let mut pieces: Vec<(crate::model::Tid, crate::model::Tid, Shape)> = Vec::new();
        for r in model.everything(Some(EntityType::Face)) {
            let entity = model.entity(r).expect("a face");
            let source = if tids.contains(&entity.tid) {
                entity.tid
            } else if let Some(t) = entity.ancestry.identity.iter().find(|t| tids.contains(t)) {
                *t
            } else {
                continue;
            };
            pieces.push((source, entity.tid, entity.shape.clone()));
        }
        for (source, tid, shape) in &pieces {
            if pieces.iter().filter(|(s, _, _)| s == source).count() < 2 {
                continue;
            }
            if let Some(back) = behind(shape, cutters) {
                sides.push((id.clone(), *tid, back));
            }
        }
    }
    std::rc::Rc::make_mut(&mut model.splits).extend(sides);
    if !values::opt_bool(definition, "keepToolSurfaces")?.unwrap_or(true) {
        let mut consumed: Vec<usize> = body_tools.iter().map(|r| r.body).collect();
        consumed.dedup();
        model.remove_bodies(&consumed);
    }
    // The new edges depend on the tool faces they lie on (std tracks them from the tools, partial dependency).
    // With `ownExistingImprints`, so do edges already there that lie on the tools.
    let own_existing = values::opt_bool(definition, "ownExistingImprints")?.unwrap_or(false);
    if !tool_faces.is_empty() {
        for r in model.everything(Some(EntityType::Edge)) {
            if !split_tids.contains(&model.bodies[r.body].tid) || !(own_existing || model.info(r).is_created_by(&id)) {
                continue;
            }
            let shape = model.shape(r).clone();
            let samples: Vec<Vec3> =
                [0.0, 0.5, 1.0].iter().filter_map(|&t| shape.edge_tangent(t, false).ok().map(|a| a.origin)).collect();
            let from: Vec<crate::model::Tid> = tool_faces
                .iter()
                .filter(|(_, face)| {
                    let surface = face.face_plane().ok();
                    samples.iter().all(|p| match surface {
                        Some(plane) => values::dot(values::sub(*p, plane.origin), plane.normal).abs() < 1e-7,
                        None => occt::vertex(*p).and_then(|v| v.distance(face)).is_ok_and(|d| d.distance < 1e-7),
                    })
                })
                .map(|(tid, _)| *tid)
                .collect();
            if !from.is_empty() {
                model.add_ancestors(r, &from);
            }
        }
    }
    // The new edges: those this operation made on the split bodies.
    let mut edges = Vec::new();
    for r in model.everything(Some(EntityType::Edge)) {
        if split_tids.contains(&model.bodies[r.body].tid) && model.info(r).is_created_by(&id) {
            edges.push(tags.transient_query(&query::tid_string(model.tid(r))));
        }
    }
    Ok(values::map(vec![("splittingEdges", Value::array(edges))]))
}

/// Whether a face is behind the nearest of some tools: on the side opposite its normal there.
fn behind(face: &Shape, tools: &[Shape]) -> Option<bool> {
    let p = face.face_inner_point().ok()?;
    let point = occt::vertex(p).ok()?;
    let mut nearest: Option<(f64, Shape, Vec3)> = None;
    for tool in tools {
        for f in tool.sub_shapes(ShapeKind::Face) {
            if let Ok(d) = point.distance(&f)
                && nearest.as_ref().is_none_or(|(best, _, _)| d.distance < *best)
            {
                nearest = Some((d.distance, f, d.b));
            }
        }
    }
    let (_, f, q) = nearest?;
    let (fu, fv) = f.face_fraction(q).ok()?;
    let normal = f.face_tangent_plane(fu, fv).ok()?.normal;
    Some(values::dot(values::sub(p, q), normal) < 0.0)
}
