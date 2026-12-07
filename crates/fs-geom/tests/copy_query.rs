//! A compressed query's `COPY` finds a copy a pattern made. The V72 enclosure (asib/papr-enclosure-featurescript,
//! generated/v72_enclosure.fs, Q07) joins its outlet duct to a QRS socket that a derived feature brought in from
//! another Part Studio. std's instantiator copies each derived part in with a pattern whose id ends in an unstable
//! part, then deletes the part it copied; the join names the socket as that pattern's copy, the unstable part
//! written `*`. `evaluateQuery` threw "QueryType.COPY isn't supported yet", so the duct stayed without its socket.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// The copy that instance "1" of the pattern `derive.*` made of `original`, as Onshape's compressed queries name it.
function copyOf(original is Query) returns Query
{
    return { "queryType" : "COPY", "entityType" : EntityType.BODY, "historyType" : "CREATION", "instanceName" : "1",
            "operationId" : makeId("derive") + "*" + "opPattern", "derivedFrom" : original } as Query;
}

function volumes(context is Context, q is Query) returns array
{
    var found = [];
    for (var b in evaluateQuery(context, q))
        found = append(found, roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 3));
    return found;
}

// Two blocks, copied 20 along y by one pattern as the instantiator copies derived parts; then the blocks deleted.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("a"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(10, 10, 10) * millimeter });
    fCuboid(context, makeId("b"), { "corner1" : vector(30, 0, 0) * millimeter, "corner2" : vector(50, 10, 10) * millimeter });
    const a = qCreatedBy(makeId("a"), EntityType.BODY);
    const b = qCreatedBy(makeId("b"), EntityType.BODY);
    opPattern(context, makeId("derive") + unstableIdComponent("Auto0"), { "entities" : qUnion([a, b]),
                "transforms" : [transform(vector(0, 20, 0) * millimeter)], "instanceNames" : ["1"] });
    var found = [volumes(context, copyOf(a)), volumes(context, copyOf(b)), volumes(context, qUnion([copyOf(b)]))];
    opDeleteBodies(context, makeId("delete"), { "entities" : a });
    found = append(found, volumes(context, copyOf(b)));
    opDeleteBodies(context, makeId("deleteCopy"), { "entities" : copyOf(b) });
    return append(found, volumes(context, copyOf(a)));
}
"#;

#[test]
fn a_copy_query_finds_what_a_pattern_copied() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("copy_query.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // Each block's copy while the blocks are there, alone and in a union; the second block's copy still, once the
    // first block is deleted; and with that copy deleted too, the copy left, though the block it copied is gone.
    assert_eq!(found.unwrap(), "[ [ 1000 ] , [ 2000 ] , [ 2000 ] , [ 2000 ] , [ 1000 ] ]");
}
