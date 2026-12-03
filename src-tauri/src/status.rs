use std::{io, time::Duration};

use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

#[derive(Serialize)]
pub struct ServerStatus {
    pub online: bool,
    pub players: u32,
    pub max: u32,
}

fn put_varint(buf: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        buf.push(b);
        if v == 0 {
            break;
        }
    }
}

async fn read_varint(s: &mut TcpStream) -> io::Result<u32> {
    let mut out = 0u32;
    for i in 0..5 {
        let b = s.read_u8().await?;
        out |= ((b & 0x7F) as u32) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(out);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "varint grande demais"))
}

/// Server List Ping do Minecraft Java. Nunca falha: offline vira `online: false`.
pub async fn ping(host: &str, port: u16) -> ServerStatus {
    match timeout(Duration::from_secs(4), query(host, port)).await {
        Ok(Ok(s)) => s,
        _ => ServerStatus { online: false, players: 0, max: 0 },
    }
}

async fn query(host: &str, port: u16) -> io::Result<ServerStatus> {
    let mut s = TcpStream::connect((host, port)).await?;

    // Handshake (estado 1 = status) + pedido de status.
    let mut hs = Vec::new();
    put_varint(&mut hs, 0x00);
    put_varint(&mut hs, 0); // versão de protocolo: qualquer valor serve para status
    put_varint(&mut hs, host.len() as u32);
    hs.extend_from_slice(host.as_bytes());
    hs.extend_from_slice(&port.to_be_bytes());
    put_varint(&mut hs, 1);

    let mut pkt = Vec::new();
    put_varint(&mut pkt, hs.len() as u32);
    pkt.extend_from_slice(&hs);
    pkt.extend_from_slice(&[1, 0]);
    s.write_all(&pkt).await?;

    let _len = read_varint(&mut s).await?;
    let _id = read_varint(&mut s).await?;
    let n = read_varint(&mut s).await? as usize;
    if n > 1 << 20 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "resposta grande demais"));
    }
    let mut body = vec![0u8; n];
    s.read_exact(&mut body).await?;

    let v: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(ServerStatus {
        online: true,
        players: v["players"]["online"].as_u64().unwrap_or(0) as u32,
        max: v["players"]["max"].as_u64().unwrap_or(0) as u32,
    })
}
