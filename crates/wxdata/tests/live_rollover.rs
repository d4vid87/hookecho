//! Exercise the production pull iterator against deterministic S3 listings and chunks.
#![cfg(not(target_arch = "wasm32"))]

use nexrad_data::aws::realtime::{
    assemble_volume, ChunkIdentifier, ChunkIterator, ChunkType, RetryPolicy, VolumeIndex,
};
use nexrad_data::volume::{File, Header};
use std::sync::OnceLock;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

static FIXTURE_ORIGIN: OnceLock<String> = OnceLock::new();
const FIRST: &[u8] = include_bytes!("data/kdmx-one-sweep.bin");
const SECOND: &[u8] = include_bytes!("data/kfws-velocity-sweep.bin");

#[tokio::test]
async fn rollover_starts_at_metadata_before_newer_published_chunks() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    FIXTURE_ORIGIN
        .set(format!("http://{}", listener.local_addr().unwrap()))
        .unwrap();
    nexrad_data::aws::client::set_url_rewriter(|url| {
        let host_end = url[8..].find('/').unwrap() + 8;
        format!("{}{}", FIXTURE_ORIGIN.get().unwrap(), &url[host_end..])
    });
    let server = tokio::spawn(async move {
        let mut published_end = false;
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(socket.read_u8().await.unwrap());
            }
            let request = std::str::from_utf8(&request).unwrap();
            let path = request.split_ascii_whitespace().nth(1).unwrap();
            let response = respond(path, published_end);
            if path.ends_with("20261130-120500-003-I") {
                published_end = true;
            }
            let (status, body) = response
                .as_ref()
                .map_or(("404 Not Found", &[][..]), |body| {
                    ("200 OK", body.as_slice())
                });
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            // The test client shares this single-threaded runtime. Let it drain each
            // chunk before the next write and close first after reading Content-Length.
            for chunk in body.chunks(16 * 1024) {
                socket.write_all(chunk).await.unwrap();
                tokio::task::yield_now().await;
            }
            let mut eof = [0u8; 1];
            let _ = tokio::time::timeout(std::time::Duration::from_secs(10), socket.read(&mut eof)).await;
        }
    });
    let id = ChunkIdentifier::from_name(
        "KDMX".into(),
        VolumeIndex::new(1),
        "20261130-120000-002-E".into(),
        None,
    )
    .unwrap();
    let mut iter = ChunkIterator::from_chunk(
        "KDMX",
        id,
        RetryPolicy::default_download(),
        RetryPolicy::default_discovery(),
    );
    let start = iter.try_next().await.unwrap().unwrap();
    assert_eq!(start.identifier.name(), "20261130-120500-001-S");
    let vcp = iter.vcp().unwrap().header().pattern_number();
    assert_eq!(
        iter.try_next()
            .await
            .unwrap()
            .unwrap()
            .identifier
            .sequence(),
        2
    );
    assert!(
        iter.try_next().await.unwrap().is_none(),
        "predicted I chunk is absent"
    );
    let end = iter.reconcile().await.unwrap().unwrap();
    assert_eq!(end.identifier.sequence(), 3);
    assert_eq!(end.identifier.chunk_type(), ChunkType::End);
    let next = iter.try_next().await.unwrap().unwrap();
    assert_eq!(next.identifier.name(), "20261130-121000-001-S");
    assert_ne!(iter.vcp().unwrap().header().pattern_number(), vcp);
    let intermediate = iter.try_next().await.unwrap().unwrap();
    assert_eq!(intermediate.identifier.sequence(), 2);
    let published_end = iter.try_next().await.unwrap().unwrap();
    assert_eq!(published_end.identifier.name(), "20261130-121000-003-E");
    let scan = assemble_volume([next.chunk, intermediate.chunk, published_end.chunk]).unwrap();
    assert_eq!(
        scan.coverage_pattern_number().number(),
        iter.vcp().unwrap().header().pattern_number()
    );
    assert!(scan
        .sweeps()
        .iter()
        .any(|sweep| !sweep.radials().is_empty()));
    server.abort();
}

fn respond(path: &str, published_end: bool) -> Option<Vec<u8>> {
    let (volume, time, archive) = if path.contains("KDMX/2/") {
        (2, "20261130-120500", FIRST)
    } else if path.contains("KDMX/3/") {
        (3, "20261130-121000", SECOND)
    } else {
        return None;
    };
    if path.starts_with("/?") {
        let older = format!(
            "<Contents><Key>KDMX/{volume}/20261129-121000-001-S</Key><Size>1</Size></Contents>"
        );
        let entries: String = ["001-S", "002-I", "003-E"]
            .iter()
            .filter(|suffix| **suffix != "003-E" || published_end || volume == 3)
            .map(|suffix| {
                format!(
                    "<Contents><Key>KDMX/{volume}/{time}-{suffix}</Key><Size>1</Size></Contents>"
                )
            })
            .collect();
        return Some(format!("<ListBucketResult>{older}{entries}</ListBucketResult>").into_bytes());
    }
    let archive = File::new(archive.to_vec());
    let records = archive.records().unwrap();
    if path.ends_with("001-S") {
        let mut start = archive.data()[..std::mem::size_of::<Header>()].to_vec();
        start.extend_from_slice(records[0].data());
        return Some(start);
    }
    if path.ends_with("002-I") {
        return Some(records[1].data().to_vec());
    }
    if path.ends_with("003-E") {
        return Some(records[2].data().to_vec());
    }
    None
}
