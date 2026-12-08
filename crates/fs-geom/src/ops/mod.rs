//! Operations (`@op*`): the builtins that change a context's geometry.

mod blend;
mod curve;
mod direct;
mod extrude;
pub(crate) mod frames;
mod hole;
mod import;
mod intersection;
mod isocline;
mod merge;
mod pattern;
mod revolve;
mod shadow;
pub mod sheet_metal;
mod split;
mod surface;
mod sweep;
mod tessellated;

pub use revolve::rotation;

use crate::model::{BodyType, EntityType, FeatureId, Info, Model, NewBody, Origins};
use crate::values::{self, field};
use crate::{GeomBuiltins, model_ref, occt_error, query, regen_error};
use fs_interp::Value;
use fs_interp::builtins::{arg, context_arg};
use fs_interp::eval::{Flow, R, error};
use occt::{BooleanKind, Shape, ShapeKind, Transform, Vec3};
use std::collections::HashMap;
use std::rc::Rc;

pub fn register(m: &mut GeomBuiltins) {
    m.insert("opPoint", |_, args| {
        run_op(&args, "opPoint", |model, id, definition| {
            // Always a construction point; `origin` only marks the default origin.
            let point = values::vec3(field(definition, "point"), "opPoint point")?;
            let shape = occt::vertex(point).map_err(occt_error)?;
            add_simple(model, shape, BodyType::Point, &Info::new(id), true);
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opPlane", |_, args| {
        run_op(&args, "opPlane", |model, id, definition| {
            let plane = values::plane(field(definition, "plane"), "opPlane plane")?;
            let plane = occt::Frame { x: values::canonical_x(plane.normal), ..plane };
            let size = |key: &str| -> R<f64> {
                match field(definition, key) {
                    v if v.is_undefined() => Ok(0.15),
                    v => values::length(v, key),
                }
            };
            let (width, height) = (size("width")?, size("height")?);
            let shape =
                occt::plane_face(plane, -width / 2.0, width / 2.0, -height / 2.0, height / 2.0).map_err(occt_error)?;
            add_simple(model, shape, BodyType::Sheet, &Info::new(id), true);
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opExtrude", |_, args| run_op(&args, "opExtrude", extrude::extrude));
    m.insert("opBoolean", |_, args| run_op(&args, "opBoolean", boolean));
    m.insert("opDeleteBodies", |_, args| {
        run_op(&args, "opDeleteBodies", |model, _, definition| {
            let bodies = owner_bodies(model, field(definition, "entities"))?;
            // Outside sheet metal features, sheet metal parts can't be deleted: a failed fixture case's sheet metal
            // part stays behind in Onshape (batch 014, c006).
            if !model.sheet_metal_scope
                && bodies
                    .iter()
                    .any(|&b| !model.bodies[b].is_sheet_metal_definition() && sheet_metal::in_active_model(model, b))
            {
                return Err(regen_error("SHEET_METAL_PARTS_PROHIBITED"));
            }
            model.remove_bodies(&bodies);
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opTransform", |_, args| run_op(&args, "opTransform", transform_bodies));
    m.insert("updateSheetMetalGeometry", |_, args| run_op(&args, "updateSheetMetalGeometry", sheet_metal::update));
    m.insert("opEdgeChange", |_, args| run_op(&args, "opEdgeChange", sheet_metal::edge_change));
    m.insert("opDerip", |_, args| run_op(&args, "opDerip", sheet_metal::derip));
    m.insert("sheetMetalApplyInFlat", |_, args| run_op(&args, "sheetMetalApplyInFlat", sheet_metal::apply_in_flat));
    m.insert("opSMFlatOperation", |_, args| run_op(&args, "opSMFlatOperation", sheet_metal::flat_operation));
    m.insert("opCreateOutline", |_, args| run_op(&args, "opCreateOutline", sheet_metal::create_outline));
    m.insert("evCornerType", |interp, args| {
        let tags = crate::tags(interp)?;
        let definition = fs_interp::builtins::arg(&args, 1, "evCornerType")?.clone();
        model_ref(&args, "evCornerType", |model| sheet_metal::corner_type(&tags, model, &definition))
    });
    // The motion taking a sheet metal wall from the model into its flat pattern (batch 070 c010).
    m.insert("evSheetMetalFlatTransformation", |_, args| {
        let definition = fs_interp::builtins::arg(&args, 1, "evSheetMetalFlatTransformation")?.clone();
        model_ref(&args, "evSheetMetalFlatTransformation", |model| {
            let found = query::evaluate(model, field(&definition, "face"))?;
            let r = found.first().ok_or_else(|| regen_error("CANNOT_RESOLVE_ENTITIES"))?;
            let (linear, t) = sheet_metal::flat_transformation(model, *r).ok_or_else(|| regen_error("INVALID_INPUT"))?;
            let rows = linear.iter().map(|row| Value::array(row.iter().map(|x| Value::number(*x)).collect())).collect();
            Ok(crate::values::map(vec![
                ("linear", Value::array(rows)),
                ("translation", Value::array(vec![Value::number(t.x), Value::number(t.y), Value::number(t.z)])),
            ]))
        })
    });
    // Whether a flat pattern's bend centreline bends up, towards the flat face's normal (batch 070 c010).
    m.insert("evSheetMetalBendUp", |_, args| {
        let definition = fs_interp::builtins::arg(&args, 1, "evSheetMetalBendUp")?.clone();
        model_ref(&args, "evSheetMetalBendUp", |model| {
            let found = query::evaluate(model, field(&definition, "wireBody"))?;
            let r = found.first().ok_or_else(|| regen_error("CANNOT_RESOLVE_ENTITIES"))?;
            let up = sheet_metal::bend_up(model, r.body).ok_or_else(|| regen_error("INVALID_INPUT"))?;
            Ok(Value::bool(up))
        })
    });
    // The tools behind sheet metal holes a face pattern carries along (batch 032): each registered tool a hole
    // face lies on, with the wall it's registered on and that wall's frame (the identity: the engine keeps tools
    // where they cut). Forms aren't supported yet.
    m.insert("evSheetMetalHoleToolBodies", |_, args| {
        let definition = fs_interp::builtins::arg(&args, 1, "evSheetMetalHoleToolBodies")?.clone();
        model_ref(&args, "evSheetMetalHoleToolBodies", |model| {
            let found: Vec<crate::model::EntityRef> =
                query::evaluate(model, field(&definition, "sheetMetalHoleFaces"))?
                    .into_iter()
                    .filter(|r| r.kind == EntityType::Face)
                    .collect();
            let faces: Vec<Shape> = found.iter().map(|r| model.shape(*r).clone()).collect();
            // Only the models the faces' parts belong to.
            let models: Vec<crate::model::Tid> = found
                .iter()
                .filter_map(|r| sheet_metal::definition_of_part(model, r.body))
                .map(|d| model.bodies[d].tid)
                .collect();
            let points: Vec<occt::Vec3> = faces.iter().filter_map(|f| f.face_inner_point().ok()).collect();
            let identity = || {
                let row =
                    |i: usize| Value::array((0..3).map(|j| Value::number(if i == j { 1.0 } else { 0.0 })).collect());
                crate::values::map(vec![
                    ("linear", Value::array((0..3).map(row).collect())),
                    ("translation", Value::array(vec![Value::number(0.0); 3])),
                ])
            };
            let (mut bodies, mut walls, mut transforms) = (Vec::new(), Vec::new(), Vec::new());
            for def in model.bodies.iter().filter(|b| b.is_sheet_metal_definition() && models.contains(&b.tid)) {
                for wall in &def.faces {
                    for tool in sheet_metal::wall_tool_tids_of(&wall.attributes) {
                        let Some(body) = model.bodies.iter().find(|b| b.tid == tool) else { continue };
                        let touches = points.iter().any(|p| {
                            occt::vertex(*p).and_then(|v| v.distance(&body.shape)).is_ok_and(|d| d.distance < 1e-7)
                        });
                        if touches && !bodies.iter().any(|b: &Value| b.as_str() == Some(&query::tid_string(tool))) {
                            bodies.push(Value::string(query::tid_string(tool)));
                            walls.push(Value::string(query::tid_string(wall.tid)));
                            transforms.push(identity());
                        }
                    }
                }
            }
            Ok(crate::values::map(vec![
                ("sheetMetalHoleToolBodies", Value::array(bodies)),
                ("sheetMetalHoleToolWalls", Value::array(walls)),
                ("sheetMetalHoleToolTransforms", Value::array(transforms)),
            ]))
        })
    });
    // The tools behind sheet metal forms a face pattern carries along (batch 033): for each wall of the faces' own
    // model with a form whose part to add or remove a form face lies on, that form's part ids and the wall's frame
    // (the identity: the engine keeps tools where they form).
    m.insert("evSheetMetalFormToolBodies", |interp, args| {
        let tags = crate::tags(interp)?;
        let definition = fs_interp::builtins::arg(&args, 1, "evSheetMetalFormToolBodies")?.clone();
        model_ref(&args, "evSheetMetalFormToolBodies", |model| {
            let found: Vec<crate::model::EntityRef> =
                query::evaluate(model, field(&definition, "sheetMetalFormFaces"))?
                    .into_iter()
                    .filter(|r| r.kind == EntityType::Face)
                    .collect();
            let points: Vec<occt::Vec3> =
                found.iter().filter_map(|r| model.shape(*r).face_inner_point().ok()).collect();
            let models: Vec<crate::model::Tid> = found
                .iter()
                .filter_map(|r| sheet_metal::definition_of_part(model, r.body))
                .map(|d| model.bodies[d].tid)
                .collect();
            let identity =
                tags.transform([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], occt::Vec3::new(0.0, 0.0, 0.0));
            let mut out: Vec<(&str, Value)> = Vec::new();
            let mut keys: Vec<String> = Vec::new();
            let mut values: Vec<Value> = Vec::new();
            for def in model.bodies.iter().filter(|b| b.is_sheet_metal_definition() && models.contains(&b.tid)) {
                for wall in &def.faces {
                    let mut tools = Vec::new();
                    for (positive, negative) in sheet_metal::wall_form_parts(&wall.attributes) {
                        let touches = |t: Option<crate::model::Tid>| {
                            t.and_then(|t| model.bodies.iter().find(|b| b.tid == t)).is_some_and(|body| {
                                points.iter().any(|p| {
                                    occt::vertex(*p)
                                        .and_then(|v| v.distance(&body.shape))
                                        .is_ok_and(|d| d.distance < 1e-7)
                                })
                            })
                        };
                        if touches(positive) || touches(negative) {
                            if let Some(t) = positive.or(negative) {
                                tools.push(Value::string(query::tid_string(t)));
                            }
                        }
                    }
                    if !tools.is_empty() {
                        keys.push(query::tid_string(wall.tid));
                        values.push(crate::values::map(vec![
                            ("formToolBodies", Value::array(tools)),
                            ("transform", identity.clone()),
                        ]));
                    }
                }
            }
            for (k, v) in keys.iter().zip(values) {
                out.push((k.as_str(), v));
            }
            Ok(crate::values::map(out))
        })
    });
    m.insert("opTessellatedLoft", |_, args| run_op(&args, "opTessellatedLoft", tessellated::loft));
    m.insert("evTessellatedLoftMatches", |interp, args| {
        let tags = crate::tags(interp)?;
        let definition = fs_interp::builtins::arg(&args, 1, "evTessellatedLoftMatches")?.clone();
        model_ref(&args, "evTessellatedLoftMatches", |model| tessellated::matches(&tags, model, &definition))
    });
    m.insert("opRevolve", |_, args| run_op(&args, "opRevolve", revolve::revolve));
    m.insert("opSphere", |_, args| {
        run_op(&args, "opSphere", |model, id, definition| {
            let center = values::vec3(field(definition, "center"), "opSphere center")?;
            let radius = values::length(field(definition, "radius"), "opSphere radius")?;
            let shape = occt::sphere(center, radius).map_err(occt_error)?;
            add_simple(model, shape, BodyType::Solid, &Info::new(id), false);
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opHole", |_, args| run_op(&args, "opHole", hole::hole));
    m.insert("opMergeContexts", |_, args| {
        let (_, definition) = id_and_definition(&args, "opMergeContexts")?;
        let source = crate::model_of(field(&definition, "contextFrom"), "opMergeContexts", |other| {
            merge::read(other, &definition)
        })?;
        run_op(&args, "opMergeContexts", |model, id, definition| merge::merge(model, id, definition, &source))
    });
    m.insert("opCreateIsocline", |_, args| run_op(&args, "opCreateIsocline", isocline::create));
    m.insert("opSplitByIsocline", |_, args| run_op(&args, "opSplitByIsocline", isocline::split));
    m.insert("opNameEntity", |_, args| {
        run_op(&args, "opNameEntity", |model, _, definition| {
            let name: Rc<str> = field(definition, "entityName").as_str().unwrap_or_default().into();
            let found = query::evaluate(model, field(definition, "entity"))?;
            let tids: Vec<crate::model::Tid> = found.iter().map(|r| model.tid(*r)).collect();
            Rc::make_mut(&mut model.names).extend(tids.into_iter().map(|t| (name.clone(), t)));
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opCreateCompositePart", |_, args| {
        run_op(&args, "opCreateCompositePart", |model, id, definition| {
            // A body holding other bodies: its shape is theirs together, its entities are theirs.
            // A composite part may hold another (a cut list's open composite holds a frame's closed composite
            // segment, batch 035), unless the bodies in that are given too.
            let given = owner_bodies(model, field(definition, "bodies"))?;
            let bodies: Vec<usize> = given
                .iter()
                .copied()
                .filter(|&b| match &model.bodies[b].composite {
                    None => true,
                    Some((members, _)) => !model.composite_members(members).iter().all(|m| given.contains(m)),
                })
                .collect();
            if bodies.is_empty() {
                return Err(regen_error("COMPOSITE_PART_SELECT_BODIES"));
            }
            let closed = values::opt_bool(definition, "closed")?.unwrap_or(false);
            let shapes: Vec<Shape> = bodies.iter().map(|&b| model.bodies[b].shape.clone()).collect();
            let members: Rc<[crate::model::Tid]> = bodies.iter().map(|&b| model.bodies[b].tid).collect();
            let info = Info::new(id);
            let mut new = NewBody::new(occt::compound(&shapes), BodyType::Composite, info.clone());
            new.composite = Some((members, closed));
            model.add_body(new, &Origins::default(), &info, &|_| None);
            Ok(Value::UNDEFINED)
        })
    });
    // Bodies added to or removed from a composite part (an aligned section's rotated copies of a composite's parts,
    // `sectionPart`): the composite keeps its identity.
    m.insert("opModifyCompositePart", |_, args| {
        run_op(&args, "opModifyCompositePart", |model, id, definition| {
            let composite = owner_bodies(model, field(definition, "composite"))?
                .into_iter()
                .find(|&b| model.bodies[b].composite.is_some())
                .ok_or_else(|| regen_error("COMPOSITE_PART_SELECT_BODIES"))?;
            let optional = |model: &Model, key: &str| -> R<Vec<usize>> {
                match field(definition, key) {
                    v if v.is_undefined() => Ok(Vec::new()),
                    v => owner_bodies(model, v),
                }
            };
            let (add, remove) = (optional(model, "toAdd")?, optional(model, "toRemove")?);
            let old = model.bodies[composite].clone();
            let (members, closed) = old.composite.clone().expect("a composite");
            let removed: Vec<crate::model::Tid> = remove.iter().map(|&b| model.bodies[b].tid).collect();
            let mut tids: Vec<crate::model::Tid> = members.iter().copied().filter(|t| !removed.contains(t)).collect();
            for &b in &add {
                let tid = model.bodies[b].tid;
                if b != composite && !tids.contains(&tid) {
                    tids.push(tid);
                }
            }
            let shapes: Vec<Shape> = model.composite_members(&tids).iter().map(|&b| model.bodies[b].shape.clone()).collect();
            let info = Info::new(id);
            let mut new = NewBody { tid: Some(old.tid), ..NewBody::replacing(&old, occt::compound(&shapes)) };
            new.composite = Some((tids.into(), closed));
            model.remove_bodies(&[composite]);
            model.add_body(new, &Origins::default(), &info, &|_| None);
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opPattern", |_, args| run_op(&args, "opPattern", pattern::pattern));
    m.insert("opSplitPart", |_, args| run_op(&args, "opSplitPart", split::split_part));
    m.insert("opSplitEdges", |_, args| run_op(&args, "opSplitEdges", split::split_edges));
    m.insert("opImportForeign", |_, args| run_op(&args, "opImportForeign", import::import_foreign));
    m.insert("opBooleanedPattern", |_, args| run_op(&args, "opBooleanedPattern", pattern::booleaned_pattern));
    // Sheets turned inside out: their faces' normals reversed, their entities kept (batch 100 c001).
    m.insert("opFlipOrientation", |_, args| {
        run_op(&args, "opFlipOrientation", |model, _id, definition| {
            for b in owner_bodies(model, field(definition, "bodies"))? {
                if model.bodies[b].body_type != BodyType::Sheet {
                    continue;
                }
                model.update_body(b, |body| {
                    body.shape = body.shape.reversed();
                    for face in &mut body.faces {
                        face.shape = face.shape.reversed();
                    }
                });
            }
            Ok(Value::UNDEFINED)
        })
    });
    m.insert("opCreateBSplineSurface", |_, args| {
        run_op(&args, "opCreateBSplineSurface", surface::create_bspline_surface)
    });
    m.insert("opSplitBySelfShadow", |_, args| run_op(&args, "opSplitBySelfShadow", shadow::split_by_self_shadow));
    m.insert("opSplitFace", |interp, args| {
        let tags = crate::tags(interp)?;
        run_op(&args, "opSplitFace", |model, id, definition| split::split_face(model, id, definition, &tags))
    });
    m.insert("opFillet", |_, args| run_op(&args, "opFillet", blend::fillet));
    m.insert("opChamfer", |_, args| run_op(&args, "opChamfer", blend::chamfer));
    m.insert("opModifyFillet", |_, args| run_op(&args, "opModifyFillet", blend::modify_fillet));
    m.insert("opFullRoundFillet", |_, args| run_op(&args, "opFullRoundFillet", blend::full_round));
    m.insert("opFaceBlend", |_, args| run_op(&args, "opFaceBlend", blend::face_blend));
    m.insert("opShell", |_, args| run_op(&args, "opShell", direct::shell));
    m.insert("opDraft", |_, args| run_op(&args, "opDraft", direct::draft));
    m.insert("opBodyDraft", |_, args| run_op(&args, "opBodyDraft", direct::body_draft));
    m.insert("opThicken", |_, args| run_op(&args, "opThicken", direct::thicken));
    m.insert("opOffsetFace", |_, args| run_op(&args, "opOffsetFace", direct::offset_face));
    m.insert("opDeleteFace", |_, args| run_op(&args, "opDeleteFace", direct::delete_face));
    m.insert("opReplaceFace", |_, args| run_op(&args, "opReplaceFace", direct::replace_face));
    m.insert("opMoveFace", |_, args| run_op(&args, "opMoveFace", direct::move_face));
    m.insert("opOffsetWire", |_, args| run_op(&args, "opOffsetWire", direct::offset_wire));
    m.insert("opSweep", |_, args| run_op(&args, "opSweep", sweep::sweep));
    m.insert("opLoft", |_, args| run_op(&args, "opLoft", sweep::loft));
    m.insert("opHelix", |_, args| run_op(&args, "opHelix", curve::helix));
    m.insert("opFitSpline", |_, args| run_op(&args, "opFitSpline", curve::fit_spline));
    m.insert("opCreateBSplineCurve", |_, args| run_op(&args, "opCreateBSplineCurve", curve::bspline_curve));
    m.insert("opMateConnector", |_, args| run_op(&args, "opMateConnector", crate::mate::make_connector));
    m.insert("opExtractWires", |_, args| run_op(&args, "opExtractWires", surface::extract_wires));
    m.insert("opEditCurve", |_, args| run_op(&args, "opEditCurve", curve::edit_curve));
    m.insert("opPolyline", |_, args| run_op(&args, "opPolyline", curve::polyline));
    m.insert("opConstrainedSurface", |_, args| run_op(&args, "opConstrainedSurface", surface::constrained_surface));
    m.insert("opWrap", |_, args| run_op(&args, "opWrap", surface::wrap));
    m.insert("opSplineThroughEdges", |_, args| run_op(&args, "opSplineThroughEdges", surface::spline_through_edges));
    m.insert("opExtractSurface", |_, args| run_op(&args, "opExtractSurface", surface::extract_surface));
    m.insert("opIntersectFaces", |_, args| run_op(&args, "opIntersectFaces", surface::intersect_faces));
    m.insert("opFillSurface", |_, args| run_op(&args, "opFillSurface", surface::fill_surface));
    m.insert("opExtendSheetBody", |_, args| run_op(&args, "opExtendSheetBody", surface::extend_sheet));
    m.insert("opCreateCurvesOnFace", |_, args| run_op(&args, "opCreateCurvesOnFace", surface::curves_on_face));
    m.insert("opBoundarySurface", |_, args| run_op(&args, "opBoundarySurface", surface::boundary_surface));
    m.insert("opOffsetCurveOnFace", |_, args| run_op(&args, "opOffsetCurveOnFace", surface::offset_curve_on_face));
    m.insert("opEnclose", |_, args| run_op(&args, "opEnclose", surface::enclose));
    m.insert("opDropCurve", |_, args| run_op(&args, "opDropCurve", surface::drop_curve));
    m.insert("opRuledSurface", |_, args| run_op(&args, "opRuledSurface", surface::ruled_surface));
    m.insert("opMoveCurveBoundary", |_, args| run_op(&args, "opMoveCurveBoundary", surface::move_curve_boundary));
}

/// The shapes of the entities a query finds, grouped by the body that owns them, in model order.
pub(crate) fn by_body(model: &Model, query: &Value, kind: EntityType) -> R<Vec<(usize, Vec<Shape>)>> {
    let mut groups: Vec<(usize, Vec<Shape>)> = Vec::new();
    for r in query::evaluate(model, query)?.into_iter().filter(|r| r.kind == kind) {
        let shape = model.shape(r).clone();
        match groups.iter_mut().find(|(b, _)| *b == r.body) {
            Some((_, shapes)) => shapes.push(shape),
            None => groups.push((r.body, vec![shape])),
        }
    }
    groups.sort_by_key(|(b, _)| *b);
    Ok(groups)
}

/// Replaces bodies with the results of operations on them: each body's pieces keep its identity (the first piece
/// its transient id), and entities follow the operation's history; new ones are created by `id`.
pub(crate) fn replace_bodies(model: &mut Model, id: &FeatureId, results: Vec<(usize, occt::Operation)>) {
    let default = Info::new(id.clone());
    let mut added = Vec::new();
    for (b, op) in &results {
        let old = model.bodies[*b].clone();
        let origins = Rc::new(Origins::of_operation(op, &[&old]));
        let shape = op.shape();
        let solids = shape.sub_shapes(ShapeKind::Solid);
        let pieces = if solids.is_empty() { vec![shape] } else { solids };
        for (i, piece) in pieces.into_iter().enumerate() {
            let body_type = BodyType::of(&piece);
            let tid = (i == 0).then_some(old.tid);
            added.push((NewBody { tid, body_type, ..NewBody::replacing(&old, piece) }, origins.clone()));
        }
    }
    let removed: Vec<usize> = results.iter().map(|(b, _)| *b).collect();
    model.remove_bodies(&removed);
    for (new, origins) in added {
        model.add_body(new, &origins, &default, &|_| None);
    }
}

/// Runs an operation on the model. Like Onshape's, a failing operation records its error as the status of the id
/// it was given before throwing: std sometimes calls operations inside `try` and then reads that status.
fn run_op(args: &[Value], name: &str, f: impl FnOnce(&mut Model, FeatureId, &Value) -> R<Value>) -> R<Value> {
    let (id, definition) = id_and_definition(args, name)?;
    // FS_TRACE_OPS: each operation, its id, and the bodies there are after it.
    let trace = std::env::var_os("FS_TRACE_OPS").is_some();
    let traced_id = trace.then(|| id.join("/"));
    let context = context_arg(args, 0, name)?;
    let sheet_metal = fs_interp::builtins::in_sheet_metal(context);
    // What the operation's result depends on, besides the state it runs on: the id and the definition it was
    // given, and whether a sheet metal feature is running. An operation that reads anything else can't be kept.
    let feed = |feed: &mut crate::reuse::Feed| {
        feed.u64(u64::from(sheet_metal));
        for arg in &args[1..] {
            feed.value(arg);
        }
        // An import reads the file uploaded for its tab.
        if name == "opImportForeign" {
            feed.untold();
        }
    };
    let result = crate::with_context_state(context, |state| {
        crate::reuse::step(state, name, feed, |state| {
            let model = &mut state.model;
            model.sheet_metal_scope = sheet_metal;
            model.last_operation = Some(id.clone());
            let result = if !MESH_OPERATIONS.contains(&name) && names_mesh(model, &definition) {
                Err(regen_error("MESH_NOT_SUPPORTED"))
            } else {
                f(model, id, &definition)
            };
            refresh_composites(model);
            in_order_made(model);
            if let Some(op_id) = &traced_id {
                let kinds: Vec<String> = model.bodies.iter().map(|b| format!("{:?}", b.body_type)).collect();
                eprintln!("OP {name} {op_id} -> {} {}", if result.is_ok() { "ok" } else { "failed" }, kinds.join(","));
            }
            result
        })
    });
    if let Err(Flow::Throw(error)) = &result {
        let status = error.get("message").and_then(Value::as_str).unwrap_or("REGEN_ERROR");
        context.report_status(&args[1], "ERROR", status);
    }
    result
}

/// The operations a mesh body (an imported STL: triangles, no surfaces) can be given: those that only bring bodies
/// in, move, copy, group, name or delete them, and a boolean, which cuts a mesh with a block ([`cut_meshes`]) and
/// refuses the rest itself. The others work on surfaces, and OCCT crashes cutting a body without any, so they
/// refuse a mesh. (Onshape joins meshes too; that isn't modelled.)
const MESH_OPERATIONS: &[&str] = &[
    "opImportForeign",
    "opMergeContexts",
    "opTransform",
    "opPattern",
    "opDeleteBodies",
    "opCreateCompositePart",
    "opModifyCompositePart",
    "opNameEntity",
    "opBoolean",
];

/// Whether any query in an operation's definition finds something of a mesh body.
fn names_mesh(model: &Model, definition: &Value) -> bool {
    fn finds_mesh(model: &Model, value: &Value) -> bool {
        if let Some(map) = value.as_map() {
            if value.get("queryType").is_some() {
                return query::evaluate(model, value)
                    .is_ok_and(|found| found.iter().any(|r| model.bodies[r.body].shape.is_mesh()));
            }
            return map.values().any(|v| finds_mesh(model, v));
        }
        value.as_array().is_some_and(|items| items.iter().any(|v| finds_mesh(model, v)))
    }
    model.bodies.iter().any(|b| b.shape.is_mesh()) && finds_mesh(model, definition)
}

/// Puts the bodies back in the order they were first made. An operation takes out each body it changes and adds
/// what the body became at the end of the list, which is the order queries find bodies in; Onshape's bodies keep
/// their places. The PAPR enclosure's V72 (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs) extrudes
/// eight inserts at once, later moves four of them and then the other four, and names all eight by their order in
/// `qCreatedBy` of the extrude: Onshape has them as extruded, where the last moved came last here. A body's place
/// says when it was made, and what replaces a body keeps its place; the pieces of a body cut apart take new
/// places, the first of them with the body's id.
fn in_order_made(model: &mut Model) {
    if !model.bodies.is_sorted_by_key(|b| b.placed) {
        model.bodies.sort_by_key(|b| b.placed);
    }
}

/// The pieces an operation cut a body into, in the order Onshape lists them. Onshape gives the pieces no place the
/// body had: they come after every body there was, as new ones, and none of them is first for being the largest.
/// Asked in a FeatureScript evaluation (2026-12-08), Onshape lists the two pieces of a block cut across with the
/// one at the lower end first, whichever is larger, along x, y or z, cut by a slab or split by a plane; three
/// pieces cut along a block's length as the two ends, then the middle; and a block with a corner cut off as the
/// block, then the corner. The V72 enclosure names the halves of its blower mounting plate by their order, and
/// Onshape's first is the one lower in y, which has the fewer faces.
///
/// That is the order here: the pieces that hold one of the body's faces whole come first, then those made only
/// of parts of its faces and of cuts (a middle, a corner); and each lot in the order their boxes start, by x, then
/// y, then z. Which piece Onshape puts first follows from how its kernel hands down the body's faces, which isn't
/// known; this rule gives the fourteen orders above.
pub(crate) fn pieces_in_order(body: &crate::model::Body, pieces: Vec<Shape>, images: &dyn Fn(&Shape) -> Vec<Shape>) -> Vec<Shape> {
    if pieces.len() < 2 {
        return pieces;
    }
    // A face of the body is whole in a piece that has the face itself, or has the one face the operation made of
    // it with all its area (an operation rerun at another scale hands back copies of the faces it left alone).
    let whole_faces: Vec<(Shape, f64)> = body
        .faces
        .iter()
        .filter_map(|f| {
            let made = images(&f.shape);
            match &made[..] {
                [] => Some((f.shape.clone(), f64::NAN)),
                [one] => {
                    let (was, is) = (f.shape.area().ok()?, one.area().ok()?);
                    ((was - is).abs() <= 1e-9 * was.abs()).then(|| (one.clone(), is))
                }
                _ => None,
            }
        })
        .collect();
    let mut keyed: Vec<(bool, [f64; 3], Shape)> = pieces
        .into_iter()
        .map(|piece| {
            let faces = piece.sub_shapes(ShapeKind::Face);
            let only_parts = !whole_faces.iter().any(|(f, _)| faces.iter().any(|g| g.is_same(f)));
            let corner = piece.bounding_box(false).map_or([0.0; 3], |b| [b.min.x, b.min.y, b.min.z]);
            (only_parts, corner, piece)
        })
        .collect();
    // Boxes that start within a nanometre of each other start together.
    let cell = |v: f64| (v * 1e9).round() as i64;
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.map(cell).cmp(&b.1.map(cell))));
    keyed.into_iter().map(|(_, _, piece)| piece).collect()
}

/// A composite part's shape is its bodies' shapes as they are now (an aligned section cuts them, batch 090 c010).
fn refresh_composites(model: &mut Model) {
    for b in 0..model.bodies.len() {
        let Some((members, _)) = model.bodies[b].composite.clone() else { continue };
        let shapes: Vec<Shape> =
            model.composite_members(&members).iter().filter(|&&m| m != b).map(|&m| model.bodies[m].shape.clone()).collect();
        if shapes.is_empty() {
            continue;
        }
        let shape = occt::compound(&shapes);
        model.update_body(b, |body| body.shape = shape);
    }
}

fn transform_bodies(model: &mut Model, id: FeatureId, definition: &Value) -> R<Value> {
    let transform = transform(field(definition, "transform"))?;
    let bodies = composites_as_members(model, owner_bodies(model, field(definition, "bodies"))?);
    // Sheet metal parts move only with their model, which opTransform can't do (batch 012); the features move
    // their definition sheets themselves.
    if bodies.iter().any(|&b| !model.bodies[b].is_sheet_metal_definition() && sheet_metal::in_active_model(model, b)) {
        return Err(regen_error("SHEET_METAL_PARTS_PROHIBITED"));
    }
    let mut replacements = Vec::new();
    for &b in &bodies {
        let body = model.bodies[b].clone();
        let op = occt::transform(&body.shape, &transform).map_err(occt_error)?;
        let origins = Origins::of_operation(&op, &[&body]);
        // A mirrored sheet metal definition keeps its material on the mirrored side, as Onshape's does (a mirrored
        // plate is the plate's mirror image, batch 107): its faces' normals are the old ones mirrored, which a
        // reflection's surfaces, left-handed, have the other way round.
        let m = &transform.m;
        let det = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8]);
        let shape = if det < 0.0 && body.is_sheet_metal_definition() { op.shape().reversed() } else { op.shape() };
        replacements.push((shape, body, origins));
    }
    model.remove_bodies(&bodies);
    let default = Info::new(id);
    for (shape, body, origins) in replacements {
        let frame = body.frame.map(|f| transform_frame(&f, &transform));
        let moved = shape.clone();
        let b = model.add_body(NewBody { frame, ..NewBody::replacing(&body, shape) }, &origins, &default, &|_| None);
        carry_frames(model, b, &body, &moved, &transform);
    }
    Ok(Value::UNDEFINED)
}

/// The bodies, with each composite part among them given as the bodies it holds, however deep. Moving a composite
/// part moves those: the PAPR enclosure's V72 (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs, UL05)
/// shifts a board of 117 imported parts by transforming their closed composite, and Onshape's parts list has each
/// of them shifted. The composite's own shape follows from theirs. One with no bodies left is moved as it is.
fn composites_as_members(model: &Model, bodies: Vec<usize>) -> Vec<usize> {
    let mut found = Vec::new();
    let mut pending = bodies;
    let mut seen = std::collections::HashSet::new();
    while let Some(b) = pending.pop() {
        if !seen.insert(b) {
            continue;
        }
        let members: Vec<usize> = match &model.bodies[b].composite {
            Some((members, _)) => model.composite_members(members).into_iter().filter(|&m| m != b).collect(),
            None => Vec::new(),
        };
        if members.is_empty() {
            found.push(b);
        } else {
            pending.extend(members);
        }
    }
    found.sort_unstable();
    found
}

/// After `t` moved (or copied) `source` to the body `target`, whose shape is `moved`: its faces' surfaces keep
/// their own coordinate systems, moved with them, as Onshape's do (a planar face that had none recorded had the
/// canonical one: a rotated copy's plane keeps its axes, batch 037 c004), and its edges their line origins.
pub(crate) fn carry_frames(
    model: &mut Model,
    target: usize,
    source: &crate::model::Body,
    moved: &Shape,
    t: &Transform,
) {
    let point = |p: Vec3| {
        transform_frame(&occt::Frame { origin: p, normal: Vec3::new(0.0, 0.0, 1.0), x: Vec3::new(1.0, 0.0, 0.0) }, t)
            .origin
    };
    // Match each source entity to its image by where it lands: the same shape moved.
    let faces_of = |shape: &Shape| shape.sub_shapes(occt::ShapeKind::Face);
    let images = faces_of(moved);
    let source_faces = faces_of(&source.shape);
    let mut updates: Vec<(Shape, occt::Frame)> = Vec::new();
    for (i, face) in source_faces.iter().enumerate() {
        let Some(entity) = source.faces.iter().find(|f| f.shape.is_same(face)) else { continue };
        let frame = match entity.info.surface_frame {
            Some(f) => Some(f),
            None => face.face_plane().ok().map(|p| occt::Frame { x: values::canonical_x(p.normal), ..p }),
        };
        if let (Some(frame), Some(image)) = (frame, images.get(i)) {
            updates.push((image.clone(), transform_frame(&frame, t)));
        }
    }
    let edge_images = moved.sub_shapes(occt::ShapeKind::Edge);
    let mut edge_updates: Vec<(Shape, Vec3)> = Vec::new();
    let mut sense_updates: Vec<(Shape, (Vec3, Vec3))> = Vec::new();
    for (i, edge) in source.shape.sub_shapes(occt::ShapeKind::Edge).iter().enumerate() {
        let Some(entity) = source.edges.iter().find(|e| e.shape.is_same(edge)) else { continue };
        if let (Some(origin), Some(image)) = (entity.info.line_origin, edge_images.get(i)) {
            edge_updates.push((image.clone(), point(origin)));
        }
        if let (Some((p, d)), Some(image)) = (entity.info.sense, edge_images.get(i)) {
            let q = point(p);
            let direction = values::normalize(values::sub(point(values::add(p, d)), q)).unwrap_or(d);
            sense_updates.push((image.clone(), (q, direction)));
        }
    }
    model.update_body(target, |body| {
        for (image, frame) in &updates {
            if let Some(f) = body.faces.iter_mut().find(|f| f.shape.is_same(image)) {
                f.info = Rc::new(Info { surface_frame: Some(*frame), ..(*f.info).clone() });
            }
        }
        for (image, origin) in &edge_updates {
            if let Some(e) = body.edges.iter_mut().find(|e| e.shape.is_same(image)) {
                e.info = Rc::new(Info { line_origin: Some(*origin), ..(*e.info).clone() });
            }
        }
        for (image, sense) in &sense_updates {
            if let Some(e) = body.edges.iter_mut().find(|e| e.shape.is_same(image)) {
                e.info = Rc::new(Info { sense: Some(*sense), ..(*e.info).clone() });
            }
        }
    });
}

/// Gives each edge an operation made between one of its new faces and an older face the way it runs in the older
/// face's loop (anticlockwise about its outward normal), as Onshape's fillets' and chamfers' edges run (batch 088).
pub(crate) fn sense_from_older_faces(model: &mut Model, id: &FeatureId) {
    for b in 0..model.bodies.len() {
        let body = &model.bodies[b];
        let mut updates: Vec<(usize, (Vec3, Vec3))> = Vec::new();
        for (i, edge) in body.edges.iter().enumerate() {
            if !edge.info.is_created_by(id) || edge.info.sense.is_some() {
                continue;
            }
            let used = body.faces.iter().filter(|f| !f.info.is_created_by(id)).find_map(|f| {
                f.shape.sub_shapes(occt::ShapeKind::Edge).into_iter().find(|e| e.is_same(&edge.shape))
            });
            if let Some(tangent) = used.and_then(|e| e.edge_tangent(0.5, false).ok()) {
                updates.push((i, (tangent.origin, tangent.direction)));
            }
        }
        if updates.is_empty() {
            continue;
        }
        model.update_body(b, |body| {
            for (i, sense) in &updates {
                let e = &mut body.edges[*i];
                e.info = Rc::new(Info { sense: Some(*sense), ..(*e.info).clone() });
            }
        });
    }
}

/// An edge as Onshape has it: run as Onshape's runs ([`onshape_edge`]) and, where OCCT split it at seam vertices
/// (hiding the other pieces behind the one it shows), whole again: an arc across a cylinder's seam one arc (batch 138).
pub(crate) fn whole_edge(model: &Model, r: crate::model::EntityRef) -> Shape {
    let shown = onshape_edge(model, r);
    let hidden: Vec<Shape> = model.bodies[r.body]
        .shape
        .hidden_edge_pieces()
        .into_iter()
        .filter(|(s, _)| s.is_same(&shown))
        .map(|(_, h)| h)
        .collect();
    if hidden.is_empty() {
        return shown;
    }
    let pieces: Vec<Shape> = std::iter::once(shown.clone()).chain(hidden).collect();
    occt::joined_edge(&pieces).unwrap_or(shown)
}

/// An edge as Onshape's runs (`Info::sense`): its shape, turned round if it runs the other way.
pub(crate) fn onshape_edge(model: &Model, r: crate::model::EntityRef) -> Shape {
    let shape = model.shape(r).clone();
    let Some((p, d)) = model.info(r).sense else { return shape };
    let t = shape.edge_fraction(p, false).unwrap_or(0.5);
    match shape.edge_tangent(t, false) {
        Ok(a) if values::dot(a.direction, d) < 0.0 => shape.reversed(),
        _ => shape,
    }
}

pub(crate) fn id_and_definition(args: &[Value], name: &str) -> R<(FeatureId, Value)> {
    let id = values::feature_id(arg(args, 1, name)?, &format!("@{name} id"))?;
    Ok((id, arg(args, 2, name)?.clone()))
}

pub(crate) fn add_simple(
    model: &mut Model,
    shape: Shape,
    body_type: BodyType,
    info: &Rc<Info>,
    construction: bool,
) -> usize {
    let new = NewBody { construction, ..NewBody::new(shape, body_type, info.clone()) };
    model.add_body(new, &Origins::default(), info, &|_| None)
}

/// The distinct bodies that own what a query finds, in model order.
pub(crate) fn owner_bodies(model: &Model, query: &Value) -> R<Vec<usize>> {
    let mut bodies: Vec<usize> = query::evaluate(model, query)?.into_iter().map(|r| r.body).collect();
    bodies.sort_unstable();
    bodies.dedup();
    Ok(bodies)
}

/// A `Transform` map: `linear` (a 3×3 matrix as an array of rows) and `translation` (a length vector).
pub(crate) fn transform(v: &Value) -> R<Transform> {
    let linear = field(v, "linear");
    let rows = linear
        .as_array()
        .filter(|rows| rows.len() == 3)
        .ok_or_else(|| error("transform: linear must be a 3x3 matrix"))?;
    let translation = values::vec3(field(v, "translation"), "transform translation")?;
    let mut m = [0.0; 12];
    for (i, row) in rows.iter().enumerate() {
        let row = row.as_array().filter(|r| r.len() == 3).ok_or_else(|| error("transform: bad matrix row"))?;
        for (j, x) in row.iter().enumerate() {
            m[i * 4 + j] = x.as_number().ok_or_else(|| error("transform: matrix entries must be numbers"))?;
        }
    }
    m[3] = translation.x;
    m[7] = translation.y;
    m[11] = translation.z;
    Ok(Transform { m })
}

/// A coordinate system moved by a transform: its origin moved, its axes turned (and scaled back to unit length).
pub(crate) fn transform_frame(f: &occt::Frame, t: &Transform) -> occt::Frame {
    let m = &t.m;
    let linear = |v: Vec3| {
        Vec3::new(
            m[0] * v.x + m[1] * v.y + m[2] * v.z,
            m[4] * v.x + m[5] * v.y + m[6] * v.z,
            m[8] * v.x + m[9] * v.y + m[10] * v.z,
        )
    };
    let origin = values::add(linear(f.origin), Vec3::new(m[3], m[7], m[11]));
    let unit = |v: Vec3| values::normalize(v).unwrap_or(v);
    occt::Frame { origin, normal: unit(linear(f.normal)), x: unit(linear(f.x)) }
}

pub(crate) fn translation(v: Vec3) -> Transform {
    Transform { m: [1.0, 0.0, 0.0, v.x, 0.0, 1.0, 0.0, v.y, 0.0, 0.0, 1.0, v.z] }
}

/// Shapes looked up by [`Shape::is_same`].
#[derive(Default)]
pub(crate) struct ShapeSet(HashMap<u64, Vec<Shape>>);

impl ShapeSet {
    pub(crate) fn insert(&mut self, s: &Shape) {
        let entries = self.0.entry(s.hash()).or_default();
        if !entries.iter().any(|e| e.is_same(s)) {
            entries.push(s.clone());
        }
    }

    /// Adds a shape and its faces, edges and vertices.
    pub(crate) fn insert_all(&mut self, s: &Shape) {
        self.insert(s);
        for kind in [ShapeKind::Face, ShapeKind::Edge, ShapeKind::Vertex] {
            for part in s.sub_shapes(kind) {
                self.insert(&part);
            }
        }
    }

    pub(crate) fn contains(&self, s: &Shape) -> bool {
        self.0.get(&s.hash()).is_some_and(|entries| entries.iter().any(|e| e.is_same(s)))
    }
}

fn boolean(model: &mut Model, id: FeatureId, definition: &Value) -> R<Value> {
    // Union and intersection combine all the bodies; the subtractions work on each target separately.
    let (kind, per_target) = match field(definition, "operationType").as_str() {
        Some("UNION") => (BooleanKind::Union, false),
        Some("INTERSECTION") => (BooleanKind::Intersection, false),
        Some("SUBTRACTION") => (BooleanKind::Subtraction, true),
        // Removing the complement of the tools from a target keeps the part of the target inside the tools.
        Some("SUBTRACT_COMPLEMENT") => (BooleanKind::Intersection, true),
        other => return Err(error(format!("@opBoolean: operationType {other:?} isn't supported yet"))),
    };
    let tools = owner_bodies(model, field(definition, "tools"))?;
    let targets = match field(definition, "targets") {
        v if v.is_undefined() => Vec::new(),
        v => owner_bodies(model, v)?,
    };
    // A mesh can't be a tool, or be joined or intersected with the rest (an open one is a sheet, and OCCT crashes
    // looking for where it meets another).
    let is_mesh = |b: &usize| model.bodies[*b].shape.is_mesh();
    if tools.iter().any(is_mesh) || (!per_target && targets.iter().any(is_mesh)) {
        return Err(regen_error("MESH_NOT_SUPPORTED"));
    }
    // Sheets intersected with each other make the curves where they meet.
    let all: Vec<usize> = targets.iter().chain(tools.iter()).copied().collect();
    if matches!(kind, BooleanKind::Intersection)
        && !per_target
        && all.iter().all(|&b| model.bodies[b].body_type == BodyType::Sheet)
        && all.len() >= 2
    {
        let first = vec![model.bodies[all[0]].shape.clone()];
        let rest: Vec<Shape> = all[1..].iter().map(|&b| model.bodies[b].shape.clone()).collect();
        let edges = occt::section_edges(&first, &rest).map_err(|e| error(format!("@opBoolean: {e}")))?;
        model.remove_bodies(&all);
        let info = Info::new(id);
        for wire in occt::connect_edges(&edges).map_err(occt_error)? {
            model.add_body(NewBody::new(wire, BodyType::Wire, info.clone()), &Origins::default(), &info, &|_| None);
        }
        return Ok(Value::UNDEFINED);
    }
    let keep_tools = values::opt_bool(definition, "keepTools")?.unwrap_or(false);
    // Without erasing imprinted edges, faces on one surface stay apart: a jog joins its stretched strip, already
    // split where its bends go, to the rest of the plate this way (batch 013).
    let unify = values::opt_bool(definition, "eraseImprintedEdges")?.unwrap_or(true);
    let grouping = values::opt_bool(definition, "targetsAndToolsNeedGrouping")?.unwrap_or(false);
    // A mesh among the targets of a cut is cut on its triangles; the other targets go to OCCT.
    let (meshes, targets): (Vec<usize>, Vec<usize>) = targets.into_iter().partition(is_mesh);
    if meshes.is_empty() {
        boolean_bodies_with(model, id, kind, per_target, targets, tools, keep_tools, unify, grouping)?;
        return Ok(Value::UNDEFINED);
    }
    let cut = cut_meshes(model, kind, &meshes, &tools)?;
    if !targets.is_empty() {
        boolean_bodies_with(model, id.clone(), kind, per_target, targets, tools, keep_tools, unify, grouping)?;
    } else if !keep_tools {
        model.remove_bodies(&tools);
    }
    // The bodies have moved in the list; each mesh is found again by its id.
    let info = Info::new(id);
    for (tid, shape) in cut {
        let Some(b) = model.bodies.iter().position(|body| body.tid == tid) else { continue };
        let body = model.bodies[b].clone();
        model.remove_bodies(&[b]);
        if !shape.sub_shapes(ShapeKind::Face).is_empty() {
            let new = NewBody { body_type: BodyType::of(&shape), ..NewBody::replacing(&body, shape) };
            model.add_body(new, &Origins::default(), &info, &|_| None);
        }
    }
    Ok(Value::UNDEFINED)
}

/// What a cut leaves of each mesh body among its targets that it changes: the body's id and its new shape, with no
/// faces when nothing is left. Onshape cuts a mesh as it cuts a solid: the PAPR enclosure
/// (asib/papr-enclosure-featurescript) takes a section through its battery terminals by cutting every part there
/// with a block, and its battery scan, a mesh of 208 056 triangles, comes out a solid of two faces, the scan below
/// the block and the flat cut. The triangles are cut, not surfaces, so the tools must be blocks: convex, with
/// flat faces. One tool can keep what lies inside it (`SUBTRACT_COMPLEMENT`); several take away each its own.
fn cut_meshes(model: &Model, kind: BooleanKind, meshes: &[usize], tools: &[usize]) -> R<Vec<(crate::model::Tid, Shape)>> {
    let keep_inside = kind == BooleanKind::Intersection;
    if tools.is_empty() || (keep_inside && tools.len() > 1) {
        return Err(regen_error("MESH_NOT_SUPPORTED"));
    }
    let mut cut = Vec::new();
    for &mesh in meshes {
        let mut shape = model.bodies[mesh].shape.clone();
        for &tool in tools {
            if shape.sub_shapes(ShapeKind::Face).is_empty() {
                break;
            }
            shape = occt::mesh_cut(&shape, &model.bodies[tool].shape, keep_inside)
                .map_err(|_| regen_error("MESH_NOT_SUPPORTED"))?;
        }
        // A mesh no tool took anything from is left as it is, the body and its faces what they were.
        if !shape.is_same(&model.bodies[mesh].shape) {
            cut.push((model.bodies[mesh].tid, shape));
        }
    }
    Ok(cut)
}

/// A feature's union of new bodies with the bodies in its scope (std's `targetsAndToolsNeedGrouping`, as an extrude
/// adding): each tool joins the targets it touches, and through them nothing more. Targets that only touch each other
/// stay apart, and targets no tool touches are left as they were: V72's cover sits on its case, and a boss added to
/// the cover leaves the case alone (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs). Tools touching
/// each other join too. Each group lists its targets first, so the result keeps a target's identity; groups of one
/// body are left out.
fn contact_groups(model: &Model, targets: &[usize], tools: &[usize]) -> Vec<Vec<usize>> {
    const TOUCH: f64 = 1e-8;
    let tools: Vec<usize> = tools.iter().copied().filter(|t| !targets.contains(t)).collect();
    let bodies: Vec<usize> = targets.iter().chain(tools.iter()).copied().collect();
    let boxes: Vec<Option<occt::Box3>> =
        bodies.iter().map(|&b| model.bodies[b].shape.bounding_box(false).ok().filter(|x| !x.empty)).collect();
    let touch = |i: usize, j: usize| -> bool {
        if let (Some(a), Some(b)) = (&boxes[i], &boxes[j]) {
            let apart = a.min.x > b.max.x + TOUCH
                || b.min.x > a.max.x + TOUCH
                || a.min.y > b.max.y + TOUCH
                || b.min.y > a.max.y + TOUCH
                || a.min.z > b.max.z + TOUCH
                || b.min.z > a.max.z + TOUCH;
            if apart {
                return false;
            }
        }
        let (a, b) = (&model.bodies[bodies[i]].shape, &model.bodies[bodies[j]].shape);
        a.distance(b).is_ok_and(|d| d.distance <= TOUCH)
    };
    // Union-find over the bodies; a tool links to the targets and tools it touches.
    let mut parent: Vec<usize> = (0..bodies.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let first_tool = targets.len();
    for i in first_tool..bodies.len() {
        for j in 0..bodies.len() {
            if j == i || (j >= first_tool && j < i) || !touch(i, j) {
                continue;
            }
            let (a, b) = (root(&mut parent, i), root(&mut parent, j));
            if a != b {
                parent[a] = b;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..bodies.len() {
        let r = root(&mut parent, i);
        match groups.iter_mut().find(|(g, _)| *g == r) {
            Some((_, members)) => members.push(bodies[i]),
            None => groups.push((r, vec![bodies[i]])),
        }
    }
    groups
        .into_iter()
        .map(|(_, members)| members)
        .filter(|members| members.len() > 1 && members.iter().any(|b| tools.contains(b)))
        .collect()
}

/// A boolean of bodies: all of them together, or (`per_target`) the tools with each target separately. The results
/// replace the bodies used.
/// Whether a sheet has a planar face lying in the plane of one of these faces but facing the other way.
fn faces_against(faces: &[Shape], sheet: &Shape) -> bool {
    let planes: Vec<occt::Frame> = faces.iter().filter_map(|f| f.face_plane().ok()).collect();
    sheet.sub_shapes(ShapeKind::Face).iter().filter_map(|f| f.face_plane().ok()).any(|p| {
        planes.iter().any(|q| {
            let n = crate::values::dot(p.normal, q.normal);
            n < -1.0 + 1e-9 && crate::values::dot(crate::values::sub(p.origin, q.origin), q.normal).abs() < 1e-9
        })
    })
}

pub(crate) fn boolean_bodies(
    model: &mut Model,
    id: FeatureId,
    kind: BooleanKind,
    per_target: bool,
    targets: Vec<usize>,
    tools: Vec<usize>,
    keep_tools: bool,
) -> R<()> {
    boolean_bodies_with(model, id, kind, per_target, targets, tools, keep_tools, true, false)
}

/// As [`boolean_bodies`]; with `unify`, faces and edges left on one surface or curve are merged. With `grouping`
/// (`targetsAndToolsNeedGrouping`), a union joins each tool only to the targets it touches ([`contact_groups`]).
#[allow(clippy::too_many_arguments)]
fn boolean_bodies_with(
    model: &mut Model,
    id: FeatureId,
    kind: BooleanKind,
    per_target: bool,
    targets: Vec<usize>,
    tools: Vec<usize>,
    keep_tools: bool,
    unify: bool,
    grouping: bool,
) -> R<()> {
    let default = Info::new(id);
    let shapes = |bodies: &[usize]| -> Vec<Shape> { bodies.iter().map(|&b| model.bodies[b].shape.clone()).collect() };

    // Each group is (inputs whose identity the results can take, objects, tools); its inputs are replaced.
    let mut groups: Vec<(Vec<usize>, Vec<usize>, Vec<usize>)> = Vec::new();
    let mut consumed: Vec<usize> = Vec::new();
    if per_target {
        if targets.is_empty() {
            return Err(regen_error("BOOLEAN_NEED_ONE_SOLID"));
        }
        let tools: Vec<usize> = tools.into_iter().filter(|t| !targets.contains(t)).collect();
        for &target in &targets {
            groups.push((vec![target], vec![target], tools.clone()));
            consumed.push(target);
        }
        if !keep_tools {
            consumed.extend(&tools);
        }
    } else if grouping && kind == BooleanKind::Union {
        for inputs in contact_groups(model, &targets, &tools) {
            groups.push((inputs.clone(), vec![inputs[0]], inputs[1..].to_vec()));
            consumed.extend(&inputs);
        }
    } else {
        let mut inputs = targets.clone();
        inputs.extend(tools.iter().filter(|t| !targets.contains(t)));
        if inputs.len() < 2 {
            return Ok(());
        }
        groups.push((inputs.clone(), vec![inputs[0]], inputs[1..].to_vec()));
        consumed.extend(&inputs);
    }

    let mut results = Vec::new();
    let mut senses: Vec<(Shape, (Vec3, Vec3))> = Vec::new();
    for (inputs, objects, group_tools) in &groups {
        // Sheets joined face to face must face the same way to merge: turn over a tool sheet facing against a
        // target it lies on (a sheet metal tab).
        let mut tool_shapes = shapes(group_tools);
        if kind == BooleanKind::Union {
            let object_faces: Vec<Shape> =
                objects.iter().flat_map(|&b| model.bodies[b].shape.sub_shapes(ShapeKind::Face)).collect();
            for tool in tool_shapes.iter_mut() {
                if tool.sub_shapes(ShapeKind::Solid).is_empty() && faces_against(&object_faces, tool) {
                    *tool = tool.reversed();
                }
            }
        }
        let op = occt::boolean(kind, &shapes(objects), &tool_shapes, unify)
            .map_err(|e| error(format!("@opBoolean: {e}")))?;
        // A new edge where a tool's face crosses a target's runs along n_target × n_tool in Onshape (the faces' outward
        // normals in the result): a tee's joint, a hole's far rim (batches 088, 132, 135). Edges the inputs had keep
        // the way they ran (a hole's rim on its sketch's plane, a boss's foot).
        {
            let images = |faces: Vec<Shape>| -> Vec<Shape> {
                faces
                    .into_iter()
                    .flat_map(|f| {
                        let m = op.modified(&f);
                        if m.is_empty() && !op.is_deleted(&f) { vec![f] } else { m }
                    })
                    .collect()
            };
            let from_objects = images(objects.iter().flat_map(|&b| model.bodies[b].shape.sub_shapes(ShapeKind::Face)).collect());
            let from_tools = images(tool_shapes.iter().flat_map(|t| t.sub_shapes(ShapeKind::Face)).collect());
            let old_edges = images(
                objects
                    .iter()
                    .map(|&b| model.bodies[b].shape.clone())
                    .chain(tool_shapes.iter().cloned())
                    .flat_map(|s| s.sub_shapes(ShapeKind::Edge))
                    .collect(),
            );
            let result = op.shape();
            for edge in result.sub_shapes(ShapeKind::Edge) {
                if old_edges.iter().any(|e| e.is_same(&edge)) {
                    continue;
                }
                let faces = result.ancestors(&edge, ShapeKind::Face);
                if faces.len() != 2 {
                    continue;
                }
                let target = faces.iter().find(|f| from_objects.iter().any(|g| g.is_same(f)));
                let tool = faces.iter().find(|f| from_tools.iter().any(|g| g.is_same(f)));
                let (Some(target), Some(tool)) = (target, tool) else { continue };
                if target.is_same(tool) {
                    continue;
                }
                let Ok(mid) = edge.edge_tangent(0.5, false) else { continue };
                let normal = |f: &Shape| -> Option<Vec3> {
                    let (u, v) = f.face_fraction(mid.origin).ok()?;
                    f.face_tangent_plane(u, v).ok().map(|p| p.normal)
                };
                let (Some(nt), Some(nb)) = (normal(target), normal(tool)) else { continue };
                if let Some(d) = crate::values::normalize(crate::values::cross(nt, nb)) {
                    senses.push((edge, (mid.origin, d)));
                }
            }
        }
        let input_bodies: Vec<_> = inputs.iter().map(|&b| model.bodies[b].clone()).collect();
        // Faces a tool leaves in the result, such as a pocket's walls, keep the tool's creator, unless the tool is
        // kept: then they are new, made by this operation.
        let mut history_bodies: Vec<&crate::model::Body> = input_bodies.iter().map(|b| &**b).collect();
        let other_tools = group_tools.iter().filter(|t| !inputs.contains(t)).map(|&t| &*model.bodies[t]);
        let mut kept_tool_entities = Vec::new();
        if keep_tools && per_target {
            kept_tool_entities.extend(other_tools.flat_map(|b| b.all_entities()));
        } else {
            history_bodies.extend(other_tools);
        }
        let mut origins = Origins::of_operation(&op, &history_bodies);
        origins.add_derived(&op, &kept_tool_entities);
        let origins = Rc::new(origins);
        // Solids, or for sheets, shells of the faces connected through shared edges.
        let result = op.shape();
        let mut pieces = result.sub_shapes(ShapeKind::Solid);
        if pieces.is_empty() {
            pieces = occt::connected_shells(&result).map_err(occt_error)?;
            {
                // A union of sheets faces one way throughout, the way the first sheet faced (a sheet metal bend's
                // wrapped face joins its walls this way); a sheet cut keeps facing as it did (a rolled sheet metal
                // wall cut by a tool's outline, batch 072 c005, comes back turned over).
                // (Points near each face's corners too: a cut may take its middle away.)
                let reference: Vec<(Vec3, Vec3)> = objects
                    .iter()
                    .flat_map(|&b| model.bodies[b].faces.iter())
                    .flat_map(|f| {
                        let middle = f.shape.face_inner_point().ok().and_then(|p| f.shape.face_fraction(p).ok());
                        middle
                            .into_iter()
                            .chain([(0.02, 0.02), (0.98, 0.02), (0.02, 0.98), (0.98, 0.98)])
                            .filter_map(|(fu, fv)| {
                                let t = f.shape.face_tangent_plane(fu, fv).ok()?;
                                Some((t.origin, t.normal))
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
                for piece in pieces.iter_mut() {
                    let Ok(oriented) = occt::orient_sheet(piece) else { continue };
                    let agrees = reference.iter().find_map(|(p, n)| {
                        let vertex = occt::vertex(*p).ok()?;
                        let face = oriented
                            .sub_shapes(ShapeKind::Face)
                            .into_iter()
                            .find(|f| f.distance(&vertex).is_ok_and(|d| d.distance < 1e-9))?;
                        let (fu, fv) = face.face_fraction(*p).ok()?;
                        Some(crate::values::dot(face.face_tangent_plane(fu, fv).ok()?.normal, *n) > 0.0)
                    });
                    *piece = if agrees == Some(false) { oriented.reversed() } else { oriented };
                }
            }
        }
        // Each piece is of the first input with a face in it.
        let owners: Vec<usize> = pieces
            .iter()
            .map(|piece| {
                let faces = piece.sub_shapes(ShapeKind::Face);
                let owner = input_bodies.iter().position(|body| {
                    body.faces.iter().any(|f| {
                        faces.iter().any(|g| g.is_same(&f.shape))
                            || op.modified(&f.shape).iter().any(|m| faces.iter().any(|g| g.is_same(m)))
                    })
                });
                owner.unwrap_or(0)
            })
            .collect();
        // An input left in one piece is still that body, in its place. The pieces of one cut apart come after the
        // bodies there are, in the order Onshape lists them ([`pieces_in_order`]); the first is still the body
        // (in the composite parts it was in, with its mate connectors), the rest are new.
        let mut apart: Vec<Vec<Shape>> = vec![Vec::new(); input_bodies.len()];
        for (piece, owner) in pieces.into_iter().zip(owners) {
            apart[owner].push(piece);
        }
        for (owner, pieces) in apart.into_iter().enumerate() {
            let body = &input_bodies[owner];
            let whole = pieces.len() == 1;
            let images = |face: &Shape| op.modified(face);
            for (n, piece) in pieces_in_order(body, pieces, &images).into_iter().enumerate() {
                results.push((piece, body.clone(), (n == 0).then_some(body.tid), whole, origins.clone()));
            }
        }
    }
    model.remove_bodies(&consumed);
    let mut split_off: Vec<(crate::model::Tid, crate::model::Tid)> = Vec::new();
    for (solid, body, tid, in_place, origins) in results {
        // A construction plane cut away by a subtraction stays construction (an extrude's cut, an aligned section's
        // cuts of default planes' copies: batches 092, 090); kept only where a tool is, by a subtraction of its
        // complement (a crop view, batches 092 c003, 037), or by another boolean, it's construction no longer. A
        // sketch's sheet stays a sketch's.
        let construction = body.construction && matches!(kind, BooleanKind::Subtraction);
        let placed = in_place.then_some(body.placed);
        let new = NewBody { body_type: BodyType::of(&solid), tid, placed, construction, ..NewBody::replacing(&body, solid) };
        model.add_body(new, &origins, &default, &|_| None);
        let b = model.bodies.len() - 1;
        if tid.is_none() {
            split_off.push((body.tid, model.bodies[b].tid));
        }
        let updates: Vec<(usize, (Vec3, Vec3))> = model.bodies[b]
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| senses.iter().find(|(s, _)| s.is_same(&e.shape)).map(|(_, sense)| (i, *sense)))
            .collect();
        if !updates.is_empty() {
            model.update_body(b, |body| {
                for (i, sense) in &updates {
                    let e = &mut body.edges[*i];
                    e.info = Rc::new(Info { sense: Some(*sense), ..(*e.info).clone() });
                }
            });
        }
    }
    join_composites(model, &split_off);
    Ok(())
}

/// The pieces split off bodies join the composite parts those bodies are in: `split_off` pairs each body's id with
/// a new piece's. Onshape's composite part of a block and another, the block then cut in two, holds all three
/// (asked in a FeatureScript evaluation, 2026-12-08).
pub(crate) fn join_composites(model: &mut Model, split_off: &[(crate::model::Tid, crate::model::Tid)]) {
    if split_off.is_empty() {
        return;
    }
    for b in 0..model.bodies.len() {
        let Some((members, closed)) = model.bodies[b].composite.clone() else { continue };
        if !split_off.iter().any(|(body, _)| members.contains(body)) {
            continue;
        }
        let mut joined = Vec::new();
        for member in members.iter() {
            joined.push(*member);
            joined.extend(split_off.iter().filter(|(body, _)| body == member).map(|(_, piece)| *piece));
        }
        model.update_body(b, |composite| composite.composite = Some((joined.into(), closed)));
    }
}
