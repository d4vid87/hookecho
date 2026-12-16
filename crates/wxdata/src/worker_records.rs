//! Independent Archive II records can be decompressed on separate browser
//! workers. Reuse the normal decoders to interpret the messages in file order.

use nexrad_data::aws::realtime::{assemble_volume, Chunk};
use nexrad_data::volume::{File, Header, Record};

pub fn inflate(input: &[u8]) -> anyhow::Result<Vec<u8>> {
    let record = Record::from_slice(input).decompress()?;
    Ok(record.into_bytes())
}

/// In a file the prefix is just the volume header. In a live stream it is
/// the complete start chunk (header plus strategy and site data).
pub fn finish(prefix: Vec<u8>, bodies: Vec<Vec<u8>>, live: bool) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(prefix.len() >= size_of::<Header>(), "short volume header");
    let file = File::new(prefix);
    let records = bodies.into_iter().map(Record::new);
    let scan = if live {
        let start = std::iter::once(Chunk::Start(file));
        assemble_volume(start.chain(records.map(Chunk::IntermediateOrEnd)))?
    } else {
        let scan = file.scan_records(records.collect())?;
        anyhow::ensure!(!scan.sweeps().is_empty(), "volume contains no radar sweeps");
        scan
    };
    Ok(postcard::to_allocvec(&scan)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_and_live_preserve_complete_scan_bytes() {
        for bytes in [
            include_bytes!("../tests/data/kdmx-one-sweep.bin").as_slice(),
            include_bytes!("../tests/data/kfws-velocity-sweep.bin").as_slice(),
        ] {
            let file = File::new(bytes.to_vec());
            let records = file.records().unwrap();
            let header = size_of::<Header>();
            let inflate_from = |start| {
                records[start..]
                    .iter()
                    .map(|r| inflate(r.data()).unwrap())
                    .collect()
            };
            let archive = finish(bytes[..header].to_vec(), inflate_from(0), false).unwrap();
            assert!(archive == postcard::to_allocvec(&file.scan().unwrap()).unwrap());
            let first = bytes[..header + records[0].data().len()].to_vec();
            let live = finish(first.clone(), inflate_from(1), true).unwrap();
            let chunks = std::iter::once(Chunk::Start(File::new(first)))
                .chain(records.into_iter().skip(1).map(Chunk::IntermediateOrEnd));
            assert!(live == postcard::to_allocvec(&assemble_volume(chunks).unwrap()).unwrap());
        }
        assert!(inflate(&[0, 0, 0, 4, b'B', b'Z']).is_err());
        assert!(finish(vec![], vec![], false).is_err());
    }
}
