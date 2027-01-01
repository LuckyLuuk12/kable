use api_types::worlds::{WorldChunk, WorldChunkCompression, WorldRegion, WorldRegionStorage};
use std::path::Path;

const SECTOR_SIZE: u64 = 4096;
const HEADER_SIZE: u64 = SECTOR_SIZE * 2;
const CHUNK_COUNT: usize = 1024;

pub async fn load_directory(path: impl AsRef<Path>) -> Result<WorldRegionStorage, String> {
    let path = path.as_ref();

    if !crate::system::fs::is_dir(path).await? {
        return Ok(WorldRegionStorage {
            path: path.to_string_lossy().into_owned(),
            region_count: "0".to_owned(),
            chunk_count: "0".to_owned(),
            total_size: "0".to_owned(),
            regions: Vec::new(),
        });
    }

    let entries = crate::system::fs::read_dir(path).await?;

    let mut regions = Vec::new();
    let mut total_size = 0u64;
    let mut chunk_count = 0u64;

    for region_path in entries {
        if region_path.extension().and_then(|value| value.to_str()) != Some("mca") {
            continue;
        }

        let Some((x, z)) = parse_region_filename(&region_path) else {
            continue;
        };

        if let Ok(region) = load(&region_path, x, z).await {
            total_size += region.size.parse::<u64>().unwrap_or(0);
            chunk_count += region.chunk_count as u64;
            regions.push(region);
        }
    }

    regions.sort_by_key(|region| (region.x, region.z));

    Ok(WorldRegionStorage {
        path: path.to_string_lossy().into_owned(),
        region_count: regions.len().to_string(),
        chunk_count: chunk_count.to_string(),
        total_size: total_size.to_string(),
        regions,
    })
}

/// Reads only the chunk table, because region files take many megabytes.
async fn read_header(path: &Path) -> Result<(Vec<u8>, std::fs::Metadata), String> {
    use tokio::io::AsyncReadExt;

    let describe = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::UnexpectedEof => format!("Region file is smaller than its required header: {}", path.display()),
        _ => format!("Failed to read region file {}: {error}", path.display()),
    };

    let mut file = tokio::fs::File::open(path).await.map_err(describe)?;
    let metadata = file.metadata().await.map_err(describe)?;
    let mut header = vec![0; HEADER_SIZE as usize];

    file.read_exact(&mut header).await.map_err(describe)?;

    Ok((header, metadata))
}

pub async fn load(path: impl AsRef<Path>, x: i32, z: i32) -> Result<WorldRegion, String> {
    let path = path.as_ref();

    let (data, metadata) = read_header(path).await?;

    let mut chunks = Vec::with_capacity(CHUNK_COUNT);
    let mut chunk_count = 0i32;

    for index in 0..CHUNK_COUNT {
        let location_offset = index * 4;

        let sector_offset = read_u24(&data[location_offset..location_offset + 3]);
        let sector_count = data[location_offset + 3];

        let timestamp_offset = SECTOR_SIZE as usize + index * 4;

        let timestamp = u32::from_be_bytes([
            data[timestamp_offset],
            data[timestamp_offset + 1],
            data[timestamp_offset + 2],
            data[timestamp_offset + 3],
        ]);

        let local_x = (index % 32) as i32;
        let local_z = (index / 32) as i32;

        let chunk_x = x * 32 + local_x;
        let chunk_z = z * 32 + local_z;

        if sector_offset == 0 || sector_count == 0 {
            continue;
        }

        chunk_count += 1;

        chunks.push(WorldChunk {
            x: chunk_x,
            z: chunk_z,
            region_x: x,
            region_z: z,
            sector_offset: sector_offset as i32,
            sector_count: sector_count as i32,
            timestamp: if timestamp == 0 { None } else { Some(timestamp.to_string()) },
            compression: None,
            compressed_size: None,
            data: None,
        });
    }

    Ok(WorldRegion { x, z, path: path.to_string_lossy().into_owned(), size: metadata.len().to_string(), chunk_count, chunks })
}

pub async fn load_chunk(path: impl AsRef<Path>, local_x: u8, local_z: u8) -> Result<WorldChunk, String> {
    if local_x >= 32 || local_z >= 32 {
        return Err(format!("Invalid local chunk coordinates: {}, {}", local_x, local_z));
    }

    let path = path.as_ref();
    let (data, metadata) = read_header(path).await?;

    let index = local_z as usize * 32 + local_x as usize;
    let location_offset = index * 4;

    let sector_offset = read_u24(&data[location_offset..location_offset + 3]);
    let sector_count = data[location_offset + 3];

    if sector_offset == 0 || sector_count == 0 {
        return Err(format!("Chunk {}:{} does not exist in {}", local_x, local_z, path.display()));
    }

    let timestamp_offset = SECTOR_SIZE as usize + index * 4;

    let timestamp =
        u32::from_be_bytes([data[timestamp_offset], data[timestamp_offset + 1], data[timestamp_offset + 2], data[timestamp_offset + 3]]);

    let start = u64::from(sector_offset) * SECTOR_SIZE;
    let allocated = u64::from(sector_count) * SECTOR_SIZE;

    if start + allocated > metadata.len() {
        return Err(format!("Chunk extends beyond region file: {}", path.display()));
    }

    let data = read_sectors(path, start, allocated as usize).await?;
    let length = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);

    if length < 1 {
        return Err("Invalid chunk length: missing compression byte".into());
    }

    let compression = WorldChunkCompression::from_id(data[4])?;

    let compressed_end = length as usize + 4;

    if compressed_end > data.len() {
        return Err("Chunk data extends beyond allocated sectors".into());
    }

    let compressed_size = length - 1;

    Ok(WorldChunk {
        x: local_x as i32,
        z: local_z as i32,
        region_x: 0,
        region_z: 0,
        sector_offset: sector_offset as i32,
        sector_count: sector_count as i32,
        timestamp: if timestamp == 0 { None } else { Some(timestamp.to_string()) },
        compression: Some(compression),
        compressed_size: Some(compressed_size as i32),
        data: Some(data[5..compressed_end].to_vec()),
    })
}

/// Reads the sectors of one chunk. There is at least one, so the result always has a chunk header.
async fn read_sectors(path: &Path, start: u64, length: usize) -> Result<Vec<u8>, String> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let describe = |error: std::io::Error| format!("Failed to read chunk from {}: {error}", path.display());
    let mut file = tokio::fs::File::open(path).await.map_err(describe)?;
    let mut data = vec![0; length];

    file.seek(std::io::SeekFrom::Start(start)).await.map_err(describe)?;
    file.read_exact(&mut data).await.map_err(describe)?;

    Ok(data)
}

fn parse_region_filename(path: &Path) -> Option<(i32, i32)> {
    let stem = path.file_stem()?.to_str()?;
    let mut parts = stem.split('.');

    if parts.next()? != "r" {
        return None;
    }

    let x = parts.next()?.parse().ok()?;
    let z = parts.next()?.parse().ok()?;

    if parts.next().is_some() {
        return None;
    }

    Some((x, z))
}

fn read_u24(bytes: &[u8]) -> u32 {
    ((bytes[0] as u32) << 16) | ((bytes[1] as u32) << 8) | bytes[2] as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_chunks_from_a_region_file() {
        let folder = tempfile::tempdir().expect("a temporary folder can be created");
        let path = folder.path().join("r.1.-1.mca");

        // Chunk (3, 2) in the sector after the header: 4 bytes long, zlib, "abc".
        let mut file = vec![0; SECTOR_SIZE as usize * 3];
        let entry = (2 * 32 + 3) * 4;
        file[entry..entry + 4].copy_from_slice(&[0, 0, 2, 1]);
        file[SECTOR_SIZE as usize + entry..SECTOR_SIZE as usize + entry + 4].copy_from_slice(&7u32.to_be_bytes());
        file[HEADER_SIZE as usize..HEADER_SIZE as usize + 8].copy_from_slice(&[0, 0, 0, 4, 2, b'a', b'b', b'c']);
        std::fs::write(&path, &file).expect("the file can be written");

        let region = load(&path, 1, -1).await.expect("the region is valid");
        assert_eq!((region.chunk_count, region.chunks[0].x, region.chunks[0].z), (1, 35, -30));
        assert_eq!(region.size, file.len().to_string());

        let chunk = load_chunk(&path, 3, 2).await.expect("the chunk is valid");
        assert_eq!(chunk.data.as_deref(), Some(b"abc".as_slice()));
        assert_eq!(chunk.timestamp.as_deref(), Some("7"));
        assert!(load_chunk(&path, 0, 0).await.is_err());

        std::fs::write(&path, "short").expect("the file can be written");
        assert!(load(&path, 1, -1).await.is_err_and(|error| error.contains("smaller than")));
    }
}
