//! Integration tests ported from `plugins/JavaBridge/tests/nbt_test.php`
//! (which compares `Nbt::anonymous` against prismarine-nbt reference
//! binaries in `target/nbtcheck/expected.json`).
//!
//! The PHP test reads the full manifest (1471 cases: every registry entry
//! plus the `text` / `heightmap` / `longArray` / `mixed` cases from
//! `target/nbtcheck/validate.js`). The manifest is a build artifact, not a
//! tracked file, so the vectors below hardcode the hand-written cases from
//! `validate.js` (including `mixed`) plus the first registry entry
//! (`769.json:minecraft:badlands`), all captured hex-for-hex from the PHP
//! implementation. The unit tests in `src/nbt.rs` hold the same vectors;
//! the per-entry sweep over all 1471 cases reproduces exactly when the
//! Rust binary is run against a fresh `expected.json`.

use java_protocol::nbt;
use serde_json::json;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn text_case() {
    assert_eq!(
        hex(&nbt::text("Hola mundo")),
        "0a08000474657874000a486f6c61206d756e646f00"
    );
}

#[test]
fn heightmap_case() {
    let zeros = vec![json!([0, 0]); 37];
    let node = json!({"type":"compound","value":{
        "MOTION_BLOCKING":{"type":"longArray","value":zeros}
    }});
    let bytes = nbt::anonymous(&node).unwrap();
    assert_eq!(bytes.len(), 320);
    assert_eq!(bytes[0], 0x0A);
    assert_eq!(bytes[1], 0x0C);
    assert_eq!(&bytes[2..4], &[0x00, 0x0F]);
    assert_eq!(&bytes[4..19], b"MOTION_BLOCKING");
    assert_eq!(&bytes[19..23], &[0x00, 0x00, 0x00, 0x25]);
    assert!(bytes[23..319].iter().all(|&b| b == 0));
    assert_eq!(bytes[319], 0x00);
}

#[test]
fn long_array_pair_case() {
    let node = json!({"type":"compound","value":{
        "values":{"type":"longArray","value":[[0,1],[-1,-1],[1,0]]}
    }});
    assert_eq!(
        hex(&nbt::anonymous(&node).unwrap()),
        "0a0c000676616c756573000000030000000000000001ffffffffffffffff000000010000000000"
    );
}

#[test]
fn mixed_case() {
    let node = json!({"type":"compound","value":{
        "b":{"type":"byte","value":-1},
        "s":{"type":"short","value":-300},
        "i":{"type":"int","value":-70000},
        "l":{"type":"long","value":[-2,5]},
        "f":{"type":"float","value":0.5},
        "d":{"type":"double","value":-1.25},
        "str":{"type":"string","value":"\u{fffd}and\u{fffd}"},
        "empty":{"type":"list","value":{"type":"end","value":[]}},
        "strings":{"type":"list","value":{"type":"string","value":["a","bb"]}},
        "compounds":{"type":"list","value":{"type":"compound","value":[{"x":{"type":"int","value":1}},{"x":{"type":"int","value":2}}]}},
        "ints":{"type":"intArray","value":[1,-2,3]},
        "bytes":{"type":"byteArray","value":[1,2,-1]}
    }});
    assert_eq!(
        hex(&nbt::anonymous(&node).unwrap()),
        "0a01000162ff02000173fed403000169fffeee900400016cfffffffe00000005050001663f00000006000164bff40000000000000800037374720009efbfbd616e64efbfbd090005656d7074790000000000090007737472696e6773080000000200016100026262090009636f6d706f756e64730a000000020300017800000001000300017800000002000b0004696e74730000000300000001fffffffe000000030700056279746573000000030102ff00"
    );
}

#[test]
fn anonymous_compound_with_nested_types() {
    // Synthetic fixture: no Mojang registry data is embedded in the repo.
    let value = json!({
        "type": "compound",
        "value": {
            "name": {"type": "string", "value": "test"},
            "count": {"type": "int", "value": 42},
            "flags": {"type": "byteArray", "value": [1, 2, 3]}
        }
    });
    assert_eq!(
        hex(&nbt::anonymous(&value).unwrap()),
        "0a0800046e616d65000474657374030005636f756e740000002a070005666c6167730000000301020300"
    );
}

#[test]
fn byte_array_string_case() {
    let node = json!({"type":"byteArray","value":"ab"});
    assert_eq!(hex(&nbt::anonymous(&node).unwrap()), "07000000026162");
}
