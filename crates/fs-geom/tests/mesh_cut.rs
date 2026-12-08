//! A mesh body is cut by a block. The PAPR enclosure (asib/papr-enclosure-featurescript) takes a section through
//! its battery terminals by cutting every part there with a block, one cut a part, and leaving out the parts the
//! cut fails on. Its battery scan is a mesh, which no operation that works on surfaces can cut (OCCT crashes on a
//! body without any), so the scan was left out of the section. Onshape cuts it: the scan comes out a solid of two
//! faces, what is left of the mesh and the flat cut, 112 576.17 mm³ of its 333 722.26 mm³.
//!
//! The mesh's triangles are clipped against the planes of the tool, which must be convex with flat faces, and
//! each plane that cuts the mesh is capped with the mesh's section there, as far as the tool's face reaches. A
//! cut keeps the mesh outside the tool, or inside it (`SUBTRACT_COMPLEMENT`). A tool with a curved face, a tool
//! that isn't convex, and a mesh as a tool or in a union are still refused (`MESH_NOT_SUPPORTED`).
//!
//! Only the enclosure's section is checked against Onshape, by its volume, box and face count; no fixture has
//! Onshape cut a mesh.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function measured(context is Context, q is Query) returns array
{
    if (isQueryEmpty(context, q))
        return ["gone"];
    const bounds = evBox3d(context, { "topology" : q, "tight" : true });
    var found = [size(evaluateQuery(context, qBodyType(q, BodyType.SOLID))), size(evaluateQuery(context, qOwnedByBody(q, EntityType.FACE)))];
    for (var corner in [bounds.minCorner, bounds.maxCorner])
        for (var i = 0; i < 3; i += 1)
            found = append(found, roundToPrecision(corner[i] / millimeter, 3));
    return append(found, roundToPrecision(evVolume(context, { "entities" : q }) / millimeter ^ 3, 3));
}

// The mesh cut by a block between two corners (in mm), keeping what is outside it or, with `inside`, inside it:
// solids, faces, box and volume, or the error the cut threw. Then how many solid bodies are left.
export function cut(element is string, corner1 is array, corner2 is array, inside is boolean) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    fCuboid(context, makeId("tool"), { "corner1" : vector(corner1) * millimeter, "corner2" : vector(corner2) * millimeter });
    var found = [];
    try silent
    {
        opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("tool"), EntityType.BODY), "targets" : mesh,
                    "operationType" : inside ? BooleanOperationType.SUBTRACT_COMPLEMENT : BooleanOperationType.SUBTRACTION });
        found = measured(context, mesh);
    }
    catch (e)
    {
        found = [e.message];
    }
    return append(found, size(evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID))));
}

// The mesh cut off at z 12.5 by a tool made of two blocks joined side by side with the edges between them left
// in, so that four of its sides are two faces each.
export function splitTool(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    fCuboid(context, makeId("left"), { "corner1" : vector(-50, -50, 12.5) * millimeter, "corner2" : vector(4, 50, 50) * millimeter });
    fCuboid(context, makeId("right"), { "corner1" : vector(4, -50, 12.5) * millimeter, "corner2" : vector(50, 50, 50) * millimeter });
    opBoolean(context, makeId("join"), { "tools" : qUnion([qCreatedBy(makeId("left"), EntityType.BODY), qCreatedBy(makeId("right"), EntityType.BODY)]),
                "operationType" : BooleanOperationType.UNION, "eraseImprintedEdges" : false });
    const tool = qCreatedBy(makeId("left"), EntityType.BODY);
    const sides = size(evaluateQuery(context, qOwnedByBody(tool, EntityType.FACE)));
    opBoolean(context, makeId("cut"), { "tools" : tool, "targets" : mesh, "operationType" : BooleanOperationType.SUBTRACTION });
    return [sides, measured(context, mesh)];
}

// The mesh cut off at z 12.5, then cut again: by a block across x 5, and by a block that reaches nothing. After
// each: the mesh measured, and how many faces the cut made.
export function twice(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    var found = [];
    var k = 0;
    for (var corners in [[vector(-50, -50, 12.5), vector(50, 50, 50)], [vector(5, -50, -50), vector(50, 50, 50)], [vector(40, 40, 40), vector(50, 50, 50)]])
    {
        fCuboid(context, makeId("tool" ~ k), { "corner1" : corners[0] * millimeter, "corner2" : corners[1] * millimeter });
        opBoolean(context, makeId("cut" ~ k), { "tools" : qCreatedBy(makeId("tool" ~ k), EntityType.BODY), "targets" : mesh, "operationType" : BooleanOperationType.SUBTRACTION });
        found = append(found, measured(context, mesh));
        found = append(found, size(evaluateQuery(context, qCreatedBy(makeId("cut" ~ k), EntityType.FACE))));
        k += 1;
    }
    return found;
}

// The mesh mirrored across the plane x = 0, then cut off at z 12.5.
export function mirrored(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    opTransform(context, makeId("mirror"), { "bodies" : mesh, "transform" : mirrorAcross(plane(vector(0, 0, 0) * millimeter, vector(1, 0, 0))) });
    var found = [measured(context, mesh)];
    fCuboid(context, makeId("tool"), { "corner1" : vector(-50, -50, 12.5) * millimeter, "corner2" : vector(50, 50, 50) * millimeter });
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("tool"), EntityType.BODY), "targets" : mesh, "operationType" : BooleanOperationType.SUBTRACTION });
    return append(found, measured(context, mesh));
}

// The mesh cut by a cylinder along z, and by a block while a solid block is cut by the same tool, which is kept.
export function others(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    fCylinder(context, makeId("round"), { "bottomCenter" : vector(5, 10, -5) * millimeter, "topCenter" : vector(5, 10, 35) * millimeter, "radius" : 2 * millimeter });
    var found = [];
    try silent
    {
        opBoolean(context, makeId("drill"), { "tools" : qCreatedBy(makeId("round"), EntityType.BODY), "targets" : mesh, "operationType" : BooleanOperationType.SUBTRACTION });
        found = append(found, "drilled");
    }
    catch (e)
    {
        found = append(found, e.message);
    }
    opDeleteBodies(context, makeId("dropRound"), { "entities" : qCreatedBy(makeId("round"), EntityType.BODY) });
    fCuboid(context, makeId("solid"), { "corner1" : vector(20, 0, 0) * millimeter, "corner2" : vector(30, 20, 30) * millimeter });
    fCuboid(context, makeId("tool"), { "corner1" : vector(-50, -50, 12) * millimeter, "corner2" : vector(50, 50, 50) * millimeter });
    const solid = qCreatedBy(makeId("solid"), EntityType.BODY);
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("tool"), EntityType.BODY), "targets" : qUnion([mesh, solid]),
                "operationType" : BooleanOperationType.SUBTRACTION, "keepTools" : true });
    found = append(found, measured(context, mesh));
    found = append(found, measured(context, solid));
    return append(found, size(evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID))));
}
"#;

type Triangles = Vec<[[f32; 3]; 3]>;

/// A block's twelve triangles, each anticlockwise seen from outside, or (`inward`) from inside: a hollow.
fn block(lo: [f32; 3], hi: [f32; 3], inward: bool) -> Triangles {
    let p = |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    let mut found = Vec::new();
    for [a, b, c, d] in [
        [p(0, 0, 0), p(0, 1, 0), p(1, 1, 0), p(1, 0, 0)],
        [p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)],
        [p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)],
        [p(0, 1, 0), p(0, 1, 1), p(1, 1, 1), p(1, 1, 0)],
        [p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)],
        [p(1, 0, 0), p(1, 1, 0), p(1, 1, 1), p(1, 0, 1)],
    ] {
        found.push(if inward { [a, c, b] } else { [a, b, c] });
        found.push(if inward { [a, d, c] } else { [a, c, d] });
    }
    found
}

fn stl(triangles: &Triangles) -> Vec<u8> {
    let mut bytes = vec![0u8; 80];
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for t in triangles {
        bytes.extend([0u8; 12]);
        for p in t {
            for x in p {
                bytes.extend(x.to_le_bytes());
            }
        }
        bytes.extend([0u8; 2]);
    }
    bytes
}

fn run(name: &str, call: String, triangles: Triangles) -> String {
    let name = name.to_string();
    run_with_large_stack(move || {
        let file = std::env::temp_dir().join(format!("fs_engine_{name}_{}.stl", std::process::id()));
        std::fs::write(&file, stl(&triangles)).unwrap();
        fs_geom::uploads::register(&name, &file);
        let mut engine = fs_geom::engine();
        let module = engine.load_source("mesh_cut.fs", SOURCE).unwrap();
        let found = engine
            .eval(module, &format!("toString({})", call.replace("MESH", &format!("\"{name}\""))))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"));
        std::fs::remove_file(&file).ok();
        found
    })
    .unwrap()
}

/// A 10 x 20 x 30 mm block from the origin.
fn plain() -> Triangles {
    block([0.0, 0.0, 0.0], [10.0, 20.0, 30.0], false)
}

#[test]
fn a_block_cuts_a_mesh_off_at_a_plane() {
    // Everything above z 12.5 goes: a solid of two faces, the mesh below and the flat cut, 10 x 20 x 12.5. The tool
    // goes too, leaving one solid.
    assert_eq!(
        run("cut_plane", "cut(MESH, [-50, -50, 12.5], [50, 50, 50], false)".into(), plain()),
        "[ 1 , 2 , 0 , 0 , 0 , 10 , 20 , 12.5 , 2500 , 1 ]"
    );
    // Keeping what is inside the tool instead: the 17.5 above.
    assert_eq!(
        run("cut_inside", "cut(MESH, [-50, -50, 12.5], [50, 50, 50], true)".into(), plain()),
        "[ 1 , 2 , 0 , 0 , 12.5 , 10 , 20 , 30 , 3500 , 1 ]"
    );
}

#[test]
fn a_block_s_corner_cuts_a_notch_in_a_mesh() {
    // The tool's edges pass through the mesh: its corner takes a 5 x 15 x 20 notch out of the block, and each of
    // its three faces there leaves a flat cut, trimmed to the face.
    assert_eq!(
        run("cut_notch", "cut(MESH, [5, 5, 10], [50, 50, 50], false)".into(), plain()),
        "[ 1 , 4 , 0 , 0 , 0 , 10 , 20 , 30 , 4500 , 1 ]"
    );
    // And kept instead of taken: the notch itself, all six of its sides. Three are the mesh's and join at the
    // block's corner, and three are cuts.
    assert_eq!(
        run("cut_corner", "cut(MESH, [5, 5, 10], [50, 50, 50], true)".into(), plain()),
        "[ 1 , 4 , 5 , 5 , 10 , 10 , 20 , 30 , 1500 , 1 ]"
    );
}

#[test]
fn a_cut_through_a_hollow_mesh_leaves_a_ring() {
    // The block with a 4 x 10 x 10 hollow in its middle, from z 10 to 20. A cut at z 15 goes through the hollow:
    // the flat cut is a ring, and the mesh below keeps its two pieces, the outside and the hollow's lower half.
    let mut hollow = plain();
    hollow.extend(block([3.0, 5.0, 10.0], [7.0, 15.0, 20.0], true));
    assert_eq!(
        run("cut_hollow", "cut(MESH, [-50, -50, 15], [50, 50, 50], false)".into(), hollow),
        "[ 1 , 3 , 0 , 0 , 0 , 10 , 20 , 15 , 2800 , 1 ]"
    );
}

#[test]
fn a_tool_s_faces_in_one_plane_cut_once() {
    // The tool's ten faces make six sides; the cut at z 12.5 is capped once, not once for each face there.
    assert_eq!(run("cut_split_tool", "splitTool(MESH)".into(), plain()), "[ 10 , [ 1 , 2 , 0 , 0 , 0 , 10 , 20 , 12.5 , 2500 ] ]");
}

#[test]
fn a_mesh_cut_once_is_cut_again() {
    // Off at z 12.5: the mesh and the flat cut, both made by the cut. Then across x 5: the first cut's face stays
    // a face, half of it, beside the mesh's and the new cut's, 5 x 20 x 12.5. Then a tool that reaches nothing: the
    // body as it was, and no face made. (The flat cut shares its corners with the mesh round it: without that the
    // second cut found the body open and was refused.)
    assert_eq!(
        run("cut_twice", "twice(MESH)".into(), plain()),
        "[ [ 1 , 2 , 0 , 0 , 0 , 10 , 20 , 12.5 , 2500 ] , 2 , [ 1 , 3 , 0 , 0 , 0 , 5 , 20 , 12.5 , 1250 ] , 3 , \
         [ 1 , 3 , 0 , 0 , 0 , 5 , 20 , 12.5 , 1250 ] , 0 ]"
    );
}

#[test]
fn a_tool_inside_a_mesh_s_material_leaves_a_void_or_itself() {
    // A block wholly inside the mesh, 6 x 10 x 10: cut out, the mesh has a void, the block's six sides facing in;
    // kept, the block itself is left.
    assert_eq!(
        run("cut_void", "cut(MESH, [2, 2, 2], [8, 12, 12], false)".into(), plain()),
        "[ 1 , 7 , 0 , 0 , 0 , 10 , 20 , 30 , 5400 , 1 ]"
    );
    assert_eq!(
        run("cut_core", "cut(MESH, [2, 2, 2], [8, 12, 12], true)".into(), plain()),
        "[ 1 , 6 , 2 , 2 , 2 , 8 , 12 , 12 , 600 , 1 ]"
    );
}

#[test]
fn a_mirrored_mesh_is_a_mesh_still() {
    // Mirrored across x = 0, the block lies from x -10 to 0 with its volume; cut off at z 12.5 it is the lower part.
    // (Mirroring a mesh crashed: OCCT was asked to put its surfaces' axes right, and a mesh has no surfaces.)
    assert_eq!(
        run("cut_mirrored", "mirrored(MESH)".into(), plain()),
        "[ [ 1 , 1 , -10 , 0 , 0 , 0 , 20 , 30 , 6000 ] , [ 1 , 2 , -10 , 0 , 0 , 0 , 20 , 12.5 , 2500 ] ]"
    );
}

#[test]
fn a_tool_clear_of_a_mesh_leaves_it_or_takes_it_all() {
    // A tool that doesn't reach the mesh leaves it whole, with its one face.
    assert_eq!(
        run("cut_clear", "cut(MESH, [40, 40, 40], [50, 50, 50], false)".into(), plain()),
        "[ 1 , 1 , 0 , 0 , 0 , 10 , 20 , 30 , 6000 , 1 ]"
    );
    // A tool that holds the whole mesh takes it away.
    assert_eq!(run("cut_all", "cut(MESH, [-50, -50, -50], [50, 50, 50], false)".into(), plain()), "[ gone , 0 ]");
}

#[test]
fn a_mesh_is_cut_beside_a_solid_and_not_by_a_round_tool() {
    // A cylinder can't cut a mesh. A block cuts the mesh and a solid block beside it in one operation, each off at
    // z 12, and is kept: three solids.
    assert_eq!(
        run("cut_others", "others(MESH)".into(), plain()),
        "[ MESH_NOT_SUPPORTED , [ 1 , 2 , 0 , 0 , 0 , 10 , 20 , 12 , 2400 ] , [ 1 , 6 , 20 , 0 , 0 , 30 , 20 , 12 , 2400 ] , 3 ]"
    );
}
