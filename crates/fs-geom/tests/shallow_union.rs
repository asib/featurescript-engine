//! A boolean OCCT can't section in metres is run in millimetres. The V72 enclosure (asib/papr-enclosure-featurescript,
//! generated/v72_enclosure.fs, features 72 to 74) sweeps a rounded Rd40 thread along a helix and adds it to its
//! filter socket, the thread's root 0.12 mm into the bore's wall. Its flanks leave the wall at 3° and 0.05 mm from
//! their edges; in metres OCCT traces part of that section along the flank's edge instead, finds the thread and the
//! socket sharing nothing, and returns both as they were. Onshape joins them.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    const mm = millimeter;
    // A plate with a hole, and a socket standing on it, its bore's radius 20.158.
    const plate = newSketchOnPlane(context, makeId("plateSketch"), { "sketchPlane" : plane(vector(0, 0, -4) * mm, vector(0, 0, 1), vector(1, 0, 0)) });
    skCircle(plate, "outer", { "center" : vector(0, 0) * mm, "radius" : 40 * mm });
    skCircle(plate, "hole", { "center" : vector(0, 0) * mm, "radius" : 15 * mm });
    skSolve(plate);
    extrude(context, makeId("plate"), { "entities" : qSketchRegion(makeId("plateSketch"), true), "endBound" : BoundingType.BLIND, "depth" : 4 * mm });
    const socket = newSketchOnPlane(context, makeId("socketSketch"), { "sketchPlane" : plane(vector(0, 0, 0) * mm, vector(0, 0, 1), vector(1, 0, 0)) });
    skCircle(socket, "outer", { "center" : vector(0, 0) * mm, "radius" : 26 * mm });
    skCircle(socket, "bore", { "center" : vector(0, 0) * mm, "radius" : 20.158 * mm });
    skSolve(socket);
    extrude(context, makeId("socket"), { "entities" : qSketchRegion(makeId("socketSketch"), true), "endBound" : BoundingType.BLIND, "depth" : 15 * mm,
                "operationType" : NewBodyOperationType.ADD });
    const cover = qCreatedBy(makeId("plate"), EntityType.BODY);
    // The thread's section in the plane y = 0, x its radius: the root at 20.28, 0.122 into the wall, between two
    // flats 0.12 wide; then rounded flanks, which leave the wall 0.05 from the flats and 3 degrees off the wall.
    const section = newSketchOnPlane(context, makeId("section"), { "sketchPlane" : plane(vector(0, 0, 0) * mm, vector(0, -1, 0), vector(1, 0, 0)) });
    const arc = function(centre is Vector, radius is number, from is number, to is number) returns map
        {
            const at = function(angle is number) returns Vector
                {
                    return (centre + radius * vector(cos(angle * radian), sin(angle * radian))) * mm;
                };
            return { "start" : at(from), "mid" : at((from + to) / 2), "end" : at(to) };
        };
    const a1 = arc(vector(18.935, -1.8145), 1.225, 0.016327256020626547, 0.7874055069245787);
    const a2 = arc(vector(20.585, 0), 1.225, 3.9289981605143716, 2.3541871466652147);
    const a3 = arc(vector(18.935, 1.8145), 1.225, -0.7874055069245787, -0.016327256020626547);
    skLineSegment(section, "l1", { "start" : vector(20.28, -1.7945) * mm, "end" : a1.start });
    skArc(section, "a1", a1);
    skLineSegment(section, "l2", { "start" : a1.end, "end" : a2.start });
    skArc(section, "a2", a2);
    skLineSegment(section, "l3", { "start" : a2.end, "end" : a3.start });
    skArc(section, "a3", a3);
    skLineSegment(section, "l4", { "start" : a3.end, "end" : vector(20.28, 1.7945) * mm });
    skLineSegment(section, "l5", { "start" : vector(20.28, 1.7945) * mm, "end" : vector(20.28, -1.7945) * mm });
    skSolve(section);
    opHelix(context, makeId("helix"), { "direction" : vector(0, 0, 1), "axisStart" : vector(0, 0, 0) * mm, "startPoint" : vector(20.28, 0, 0) * mm,
                "interval" : [0, 15 / 3.629], "clockwise" : false, "helicalPitch" : 3.629 * mm, "spiralPitch" : 0 * mm });
    sweep(context, makeId("thread"), { "bodyType" : ExtendedToolBodyType.SOLID, "operationType" : NewBodyOperationType.ADD,
                "profiles" : qSketchRegion(makeId("section"), true), "path" : qCreatedBy(makeId("helix"), EntityType.EDGE),
                "defaultScope" : false, "booleanScope" : cover });
    var volumes = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
        volumes = append(volumes, roundToPrecision(evVolume(context, { "entities" : b }) / mm ^ 3, 1));
    return [toString(getFeatureStatus(context, makeId("thread")).statusEnum), volumes];
}
"#;

#[test]
fn a_thread_sunk_a_little_into_a_bore_joins_its_wall() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("shallow_union.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // One part: the plate and socket (29 985.95), and the thread (974.4) less what it shares with them (235.9).
    assert_eq!(found.unwrap(), "[ NO_ERROR , [ 30724.4 ] ]");
}
