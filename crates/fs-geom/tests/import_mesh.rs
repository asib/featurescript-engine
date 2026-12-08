//! An uploaded STL comes in as a mesh body: its triangles and no surfaces. The PAPR enclosure
//! (asib/papr-enclosure-featurescript) derives a scan of its battery, 208 056 triangles, and moves it into place
//! beside the case; `opImportForeign` read every upload as STEP, so the battery couldn't be brought in.
//!
//! A mesh is measured, moved, copied and deleted, and a block cuts one (`mesh_cut.rs`). An operation that works on
//! surfaces refuses one (`MESH_NOT_SUPPORTED`): OCCT crashes cutting a body that has none. None of this is checked
//! against Onshape, which no fixture has import a mesh; Onshape itself cuts with meshes and joins them.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function corners(context is Context, q is Query) returns array
{
    const bounds = evBox3d(context, { "topology" : q, "tight" : true });
    var found = [];
    for (var corner in [bounds.minCorner, bounds.maxCorner])
        for (var i = 0; i < 3; i += 1)
            found = append(found, roundToPrecision(corner[i] / millimeter, 3));
    return found;
}

// A mesh body's counts: solids, faces, edges and vertices, and its volume.
export function counts(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    return [size(evaluateQuery(context, qBodyType(mesh, BodyType.SOLID))), size(evaluateQuery(context, qOwnedByBody(mesh, EntityType.FACE))),
        size(evaluateQuery(context, qOwnedByBody(mesh, EntityType.EDGE))), size(evaluateQuery(context, qOwnedByBody(mesh, EntityType.VERTEX))),
        roundToPrecision(evVolume(context, { "entities" : mesh }) / millimeter ^ 3, 3)];
}

export function probe(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    const mesh = qCreatedBy(makeId("import"), EntityType.BODY);
    var found = [size(evaluateQuery(context, qBodyType(mesh, BodyType.SOLID))), size(evaluateQuery(context, qBodyType(mesh, BodyType.SHEET)))];
    found = append(found, corners(context, mesh));
    if (found[0] == 0)
        return found;
    found = append(found, roundToPrecision(evVolume(context, { "entities" : mesh }) / millimeter ^ 3, 3));
    // Moved 3 back along y, then copied a quarter turn about z.
    opTransform(context, makeId("move"), { "bodies" : mesh, "transform" : transform(vector(0, -3, 0) * millimeter) });
    opPattern(context, makeId("copy"), { "entities" : mesh, "transforms" : [rotationAround(line(vector(0, 0, 0) * millimeter, vector(0, 0, 1)), 90 * degree)],
                "instanceNames" : ["1"] });
    const copy = qCreatedBy(makeId("copy"), EntityType.BODY);
    found = append(found, corners(context, mesh));
    found = append(found, corners(context, copy));
    found = append(found, roundToPrecision(evVolume(context, { "entities" : copy }) / millimeter ^ 3, 3));
    // A block through the mesh: cutting the block with the mesh is refused, and a point inside both finds only the
    // block.
    fCuboid(context, makeId("tool"), { "corner1" : vector(5, -5, 10) * millimeter, "corner2" : vector(50, 50, 20) * millimeter });
    var refused = "";
    try silent
    {
        opBoolean(context, makeId("cut"), { "tools" : mesh, "targets" : qCreatedBy(makeId("tool"), EntityType.BODY), "operationType" : BooleanOperationType.SUBTRACTION });
    }
    catch (e)
    {
        refused = e.message;
    }
    found = append(found, refused);
    found = append(found, size(evaluateQuery(context, qContainsPoint(qBodyType(qEverything(EntityType.BODY), BodyType.SOLID), vector(7, 5, 15) * millimeter))));
    opDeleteBodies(context, makeId("delete"), { "entities" : mesh });
    return append(found, size(evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID))));
}
"#;

/// A 10 x 20 x 30 mm block from the origin, two triangles a side, each anticlockwise seen from outside.
const BLOCK: [[[f32; 3]; 3]; 12] = [
    [[0.0, 0.0, 0.0], [0.0, 20.0, 0.0], [10.0, 20.0, 0.0]],
    [[0.0, 0.0, 0.0], [10.0, 20.0, 0.0], [10.0, 0.0, 0.0]],
    [[0.0, 0.0, 30.0], [10.0, 0.0, 30.0], [10.0, 20.0, 30.0]],
    [[0.0, 0.0, 30.0], [10.0, 20.0, 30.0], [0.0, 20.0, 30.0]],
    [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 30.0]],
    [[0.0, 0.0, 0.0], [10.0, 0.0, 30.0], [0.0, 0.0, 30.0]],
    [[0.0, 20.0, 0.0], [0.0, 20.0, 30.0], [10.0, 20.0, 30.0]],
    [[0.0, 20.0, 0.0], [10.0, 20.0, 30.0], [10.0, 20.0, 0.0]],
    [[0.0, 0.0, 0.0], [0.0, 0.0, 30.0], [0.0, 20.0, 30.0]],
    [[0.0, 0.0, 0.0], [0.0, 20.0, 30.0], [0.0, 20.0, 0.0]],
    [[10.0, 0.0, 0.0], [10.0, 20.0, 0.0], [10.0, 20.0, 30.0]],
    [[10.0, 0.0, 0.0], [10.0, 20.0, 30.0], [10.0, 0.0, 30.0]],
];

fn text_stl(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut text = String::from("solid block\n");
    for t in triangles {
        text.push_str("facet normal 0 0 0\n outer loop\n");
        for p in t {
            text.push_str(&format!("  vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        text.push_str(" endloop\nendfacet\n");
    }
    text.push_str("endsolid block\n");
    text.into_bytes()
}

fn binary_stl(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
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

fn probe(name: &str, stl: Vec<u8>) -> String {
    run(name, "probe", stl)
}

fn run(name: &str, function: &'static str, stl: Vec<u8>) -> String {
    let name = name.to_string();
    run_with_large_stack(move || {
        let file = std::env::temp_dir().join(format!("fs_engine_{name}_{}.stl", std::process::id()));
        std::fs::write(&file, stl).unwrap();
        fs_geom::uploads::register(&name, &file);
        let mut engine = fs_geom::engine();
        let module = engine.load_source("import_mesh.fs", SOURCE).unwrap();
        let found = engine
            .eval(module, &format!("toString({function}(\"{name}\"))"))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"));
        std::fs::remove_file(&file).ok();
        found
    })
    .unwrap()
}

// One solid, the block's box and volume; the box moved 3 back, and the copy's a quarter turn on with the same
// volume; the cut with the mesh refused; the point found in the block alone; and with the mesh deleted, its copy
// and the block left.
const CLOSED: &str = "[ 1 , 0 , [ 0 , 0 , 0 , 10 , 20 , 30 ] , 6000 , [ 0 , -3 , 0 , 10 , 17 , 30 ] , \
                      [ -17 , 0 , 0 , 3 , 10 , 30 ] , 6000 , MESH_NOT_SUPPORTED , 1 , 2 ]";

#[test]
fn a_text_stl_is_a_mesh_body() {
    assert_eq!(probe("mesh_text", text_stl(&BLOCK)), CLOSED);
}

#[test]
fn a_binary_stl_is_a_mesh_body() {
    assert_eq!(probe("mesh_binary", binary_stl(&BLOCK)), CLOSED);
}

#[test]
fn an_open_mesh_is_a_sheet() {
    // The block without one of its top's triangles.
    let open: Vec<[[f32; 3]; 3]> = BLOCK.iter().copied().enumerate().filter(|(i, _)| *i != 2).map(|(_, t)| t).collect();
    assert_eq!(probe("mesh_open", binary_stl(&open)), "[ 0 , 1 , [ 0 , 0 , 0 , 10 , 20 , 30 ] ]");
}

#[test]
fn a_mesh_has_a_face_for_each_piece() {
    // The block, and the block again 50 along x: one solid of two faces, with no edges or vertices. Onshape has the
    // PAPR enclosure's battery scan, a mesh in seven pieces, as one solid of seven faces, no edges and no vertices.
    let mut two = BLOCK.to_vec();
    two.extend(BLOCK.iter().map(|t| t.map(|p| [p[0] + 50.0, p[1], p[2]])));
    assert_eq!(run("mesh_two", "counts", binary_stl(&two)), "[ 1 , 2 , 0 , 0 , 12000 ]");
    assert_eq!(run("mesh_one", "counts", binary_stl(&BLOCK)), "[ 1 , 1 , 0 , 0 , 6000 ]");
}
