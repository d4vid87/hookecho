//! Bulk transfers for dense arrays in the private page ↔ worker protocol.
//! Both endpoints use the same wasm module, so even native-endian f32 grids can
//! travel unchanged. Keep human-readable formats as ordinary sequences.

use bytemuck::Pod;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn serialize<T: Pod + Serialize, S: Serializer>(values: &[T], s: S) -> Result<S::Ok, S::Error> {
    if s.is_human_readable() {
        return values.serialize(s);
    }
    s.serialize_bytes(bytemuck::cast_slice(values))
}

pub fn deserialize<'de, T: Pod + Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    if d.is_human_readable() {
        return Vec::deserialize(d);
    }
    let bytes = <&[u8]>::deserialize(d)?;
    // A postcard length prefix can leave the body unaligned. Copy into aligned
    // storage and reject a truncated element before bytemuck could pad it.
    let width = std::mem::size_of::<T>();
    if width == 0 || !bytes.len().is_multiple_of(width) {
        return Err(serde::de::Error::custom("invalid worker array length"));
    }
    Ok(bytemuck::pod_collect_to_vec(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Grid(#[serde(with = "super")] Vec<f32>);

    #[test]
    fn preserves_every_bit_even_on_unaligned_input() {
        let values = vec![
            -0.0,
            f32::from_bits(0x7fc00011),
            0.001,
            -17.5,
            f32::INFINITY,
        ];
        let encoded = postcard::to_allocvec(&Grid(values.clone())).unwrap();
        let grid: Grid = postcard::from_bytes(&encoded).unwrap();
        assert_eq!(
            grid.0.iter().map(|n| n.to_bits()).collect::<Vec<_>>(),
            values.iter().map(|n| n.to_bits()).collect::<Vec<_>>()
        );
        assert!(postcard::from_bytes::<Grid>(&[3, 0, 0, 0]).is_err());
        assert!(postcard::from_bytes::<Grid>(&[4, 0, 0, 0]).is_err());
        let empty: Grid = postcard::from_bytes(&[0]).unwrap();
        assert!(empty.0.is_empty());
    }

    #[test]
    fn retains_json_shape() {
        let grid = Grid(vec![3.0, 0.5]);
        let json = serde_json::to_string(&grid).unwrap();
        assert_eq!(json, "[3.0,0.5]");
        assert_eq!(serde_json::from_str::<Grid>(&json).unwrap().0, grid.0);
    }
}
