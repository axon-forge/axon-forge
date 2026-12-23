//! Pure-Rust Cloud Provider Integrations (zero extra Cargo dependencies):
//! - FIPS 180-4 SHA-256, RFC 2104 HMAC-SHA256, RFC 4648 Base64
//! - AWS Signature Version 4 (SigV4) signer & AWS Lightsail 1-click provisioner
//! - Vultr Cloud Compute REST API v2 provisioner
//! - Fly.io Machines API + `fly.toml` generator + `flyctl` deployer

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

pub const VULTR_API_BASE: &str = "https://api.vultr.com/v2";
pub const FLY_MACHINES_API_BASE: &str = "https://api.machines.dev/v1";

// ==================== PURE-RUST CRYPTO & ENCODING ====================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Computes SHA-256 digest (FIPS 180-4) in pure Rust.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Computes HMAC-SHA256 (RFC 2104) in pure Rust.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut inner = Vec::with_capacity(64 + data.len());
    for b in k_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    for b in k_block {
        outer.push(b ^ 0x5c);
    }
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

/// Encodes bytes as lowercase hexadecimal.
pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Encodes bytes using standard RFC 4648 Base64.
pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ==================== AWS SIGV4 SIGNER ====================

/// Computes AWS Signature Version 4 headers for JSON-target POST APIs (e.g. AWS Lightsail).
#[allow(clippy::too_many_arguments)]
pub fn sign_aws_sigv4_headers(
    access_key: &str,
    secret_key: &str,
    region: &str,
    service: &str,
    host: &str,
    amz_target: &str,
    payload: &str,
    amz_date: &str,
) -> Vec<(String, String)> {
    let date_stamp = if amz_date.len() >= 8 {
        &amz_date[..8]
    } else {
        amz_date
    };
    let payload_hash = hex_lower(&sha256(payload.as_bytes()));
    let content_type = "application/x-amz-json-1.1";

    let canonical_headers = format!(
        "content-type:{}\nhost:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\nx-amz-target:{}\n",
        content_type, host, payload_hash, amz_date, amz_target
    );
    let signed_headers = "content-type;host;x-amz-content-sha256;x-amz-date;x-amz-target";
    let canonical_request = format!(
        "POST\n/\n\n{}\n{}\n{}",
        canonical_headers, signed_headers, payload_hash
    );

    let credential_scope = format!("{}/{}/{}/aws4_request", date_stamp, region, service);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{}\n{}",
        amz_date,
        credential_scope,
        hex_lower(&sha256(canonical_request.as_bytes()))
    );

    let k_secret = format!("AWS4{}", secret_key);
    let k_date = hmac_sha256(k_secret.as_bytes(), date_stamp.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
        access_key, credential_scope, signed_headers, signature
    );

    vec![
        ("Content-Type".to_string(), content_type.to_string()),
        ("Host".to_string(), host.to_string()),
        ("X-Amz-Content-Sha256".to_string(), payload_hash),
        ("X-Amz-Date".to_string(), amz_date.to_string()),
        ("X-Amz-Target".to_string(), amz_target.to_string()),
        ("Authorization".to_string(), authorization),
    ]
}

async fn aws_lightsail_post(
    client: &reqwest::Client,
    endpoint_url: &str,
    host: &str,
    access_key: &str,
    secret_key: &str,
    region: &str,
    target: &str,
    payload: &Value,
) -> Result<(reqwest::StatusCode, String), String> {
    let payload_str = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    let amz_date = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let headers = sign_aws_sigv4_headers(
        access_key,
        secret_key,
        region,
        "lightsail",
        host,
        target,
        &payload_str,
        &amz_date,
    );

    let mut req = client.post(endpoint_url).body(payload_str);
    for (k, v) in headers {
        if !k.eq_ignore_ascii_case("host") {
            req = req.header(k, v);
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("AWS Lightsail request ({}) failed: {}", target, e))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    Ok((status, body))
}

fn extract_host_from_url(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("lightsail.eu-central-1.amazonaws.com")
        .to_string()
}

/// Provisions or reuses an AWS Lightsail Ubuntu 24.04 instance with Docker + Caddy cloud-init.
#[allow(clippy::too_many_arguments)]
pub async fn aws_lightsail_provision_instance_at(
    client: &reqwest::Client,
    endpoint_override: Option<&str>,
    access_key: &str,
    secret_key: &str,
    region: &str,
    bundle_id: &str,
    instance_name: &str,
    user_data: &str,
    existing_name: Option<&str>,
) -> Result<(String, String), String> {
    let region = if region.trim().is_empty() {
        "eu-central-1"
    } else {
        region.trim()
    };
    let endpoint = match endpoint_override {
        Some(ep) => ep.trim_end_matches('/').to_string(),
        None => format!("https://lightsail.{}.amazonaws.com", region),
    };
    let host = extract_host_from_url(&endpoint);
    let poll_delay = if endpoint_override.is_some() {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(3)
    };

    if let Some(name) = existing_name.filter(|s| !s.trim().is_empty()) {
        let (st, body) = aws_lightsail_post(
            client,
            &endpoint,
            &host,
            access_key,
            secret_key,
            region,
            "Lightsail_20161128.GetInstance",
            &json!({ "instanceName": name }),
        )
        .await?;
        if st.is_success() {
            if let Ok(val) = serde_json::from_str::<Value>(&body) {
                if let Some(ip) = val
                    .get("instance")
                    .and_then(|i| i.get("publicIpAddress"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Ok((name.to_string(), ip.to_string()));
                }
            }
        }
    }

    let az = format!("{}a", region);
    let (create_st, create_body) = aws_lightsail_post(
        client,
        &endpoint,
        &host,
        access_key,
        secret_key,
        region,
        "Lightsail_20161128.CreateInstances",
        &json!({
            "instanceNames": [instance_name],
            "availabilityZone": az,
            "blueprintId": "ubuntu_24_04",
            "bundleId": bundle_id,
            "userData": user_data
        }),
    )
    .await?;
    if !create_st.is_success() {
        return Err(format!(
            "AWS Lightsail CreateInstances failed (HTTP {}): {}",
            create_st, create_body
        ));
    }

    // Best-effort open HTTP (80) and HTTPS (443) firewall ports for Caddy auto-SSL
    for port in [80, 443] {
        let _ = aws_lightsail_post(
            client,
            &endpoint,
            &host,
            access_key,
            secret_key,
            region,
            "Lightsail_20161128.OpenInstancePublicPorts",
            &json!({
                "instanceName": instance_name,
                "portInfo": {
                    "fromPort": port,
                    "toPort": port,
                    "protocol": "tcp"
                }
            }),
        )
        .await;
    }

    for _ in 0..6 {
        let (st, body) = aws_lightsail_post(
            client,
            &endpoint,
            &host,
            access_key,
            secret_key,
            region,
            "Lightsail_20161128.GetInstance",
            &json!({ "instanceName": instance_name }),
        )
        .await?;
        if st.is_success() {
            if let Ok(val) = serde_json::from_str::<Value>(&body) {
                if let Some(ip) = val
                    .get("instance")
                    .and_then(|i| i.get("publicIpAddress"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Ok((instance_name.to_string(), ip.to_string()));
                }
            }
        }
        tokio::time::sleep(poll_delay).await;
    }

    Ok((instance_name.to_string(), String::new()))
}

// ==================== VULTR API v2 PROVISIONER ====================

/// Provisions or reuses a Vultr Cloud Compute Ubuntu 24.04 VPS (os_id 2284).
#[allow(clippy::too_many_arguments)]
pub async fn vultr_provision_instance_at(
    client: &reqwest::Client,
    base_url: &str,
    api_token: &str,
    region: &str,
    plan: &str,
    label: &str,
    user_data: &str,
    existing_id: Option<&str>,
) -> Result<(String, String), String> {
    let base = base_url.trim_end_matches('/');
    let poll_delay = if base.contains("127.0.0.1") || base.contains("localhost") {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(3)
    };

    if let Some(id) = existing_id.filter(|s| !s.trim().is_empty()) {
        let resp = client
            .get(format!("{}/instances/{}", base, id))
            .bearer_auth(api_token)
            .send()
            .await
            .map_err(|e| format!("Vultr lookup failed: {}", e))?;
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(ip) = val
                    .get("instance")
                    .and_then(|i| i.get("main_ip"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty() && *s != "0.0.0.0")
                {
                    return Ok((id.to_string(), ip.to_string()));
                }
            }
        }
    }

    let create_resp = client
        .post(format!("{}/instances", base))
        .bearer_auth(api_token)
        .json(&json!({
            "region": region,
            "plan": plan,
            "os_id": 2284,
            "label": label,
            "hostname": label,
            "user_data": base64_encode(user_data.as_bytes()),
            "enable_ipv6": true
        }))
        .send()
        .await
        .map_err(|e| format!("Vultr instance create failed: {}", e))?;
    let st = create_resp.status();
    let body = create_resp.text().await.unwrap_or_default();
    if !st.is_success() {
        return Err(format!("Vultr instance create failed (HTTP {}): {}", st, body));
    }
    let created: Value = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid Vultr create response JSON: {}", e))?;
    let instance_id = created
        .get("instance")
        .and_then(|i| i.get("id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Vultr response missing instance.id".to_string())?
        .to_string();

    if let Some(ip) = created
        .get("instance")
        .and_then(|i| i.get("main_ip"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && *s != "0.0.0.0")
    {
        return Ok((instance_id, ip.to_string()));
    }

    for _ in 0..6 {
        let resp = client
            .get(format!("{}/instances/{}", base, instance_id))
            .bearer_auth(api_token)
            .send()
            .await
            .map_err(|e| format!("Vultr poll failed: {}", e))?;
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(ip) = val
                    .get("instance")
                    .and_then(|i| i.get("main_ip"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty() && *s != "0.0.0.0")
                {
                    return Ok((instance_id, ip.to_string()));
                }
            }
        }
        tokio::time::sleep(poll_delay).await;
    }

    Ok((instance_id, String::new()))
}

// ==================== FLY.IO DEPLOY ENGINE ====================

/// Creates or updates `fly.toml` for deploying a containerized app onto Fly.io.
pub fn prepare_fly_toml(
    proj_dir: &Path,
    app_name: &str,
    region: &str,
    internal_port: u16,
) -> Result<String, String> {
    let safe_app = crate::publish::sanitize_repo_slug(app_name);
    let safe_region = if region.trim().is_empty() {
        "fra"
    } else {
        region.trim()
    };
    let fly_path = proj_dir.join("fly.toml");

    let toml_content = format!(
        r#"app = '{app}'
primary_region = '{region}'

[build]

[http_service]
  internal_port = {port}
  force_https = true
  auto_stop_machines = 'stop'
  auto_start_machines = true
  min_machines_running = 0
  processes = ['app']

[[vm]]
  memory = '512mb'
  cpu_kind = 'shared'
  cpus = 1
"#,
        app = safe_app,
        region = safe_region,
        port = internal_port
    );

    let existed = fly_path.is_file();
    if existed {
        if let Ok(existing) = fs::read_to_string(&fly_path) {
            if existing.contains(&format!("app = '{}'", safe_app))
                || existing.contains(&format!("app = \"{}\"", safe_app))
            {
                return Ok("Verified existing fly.toml configuration.".to_string());
            }
        }
    }
    fs::write(&fly_path, toml_content).map_err(|e| e.to_string())?;
    Ok(if existed {
        format!("Updated fly.toml (app={}, region={}).", safe_app, safe_region)
    } else {
        format!("Generated fly.toml (app={}, region={}).", safe_app, safe_region)
    })
}

/// Ensures the Fly.io app exists via the Machines API (`POST /v1/apps`).
pub async fn fly_machines_ensure_app_at(
    client: &reqwest::Client,
    base_url: &str,
    fly_token: &str,
    app_name: &str,
    org_slug: &str,
) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    let resp = client
        .post(format!("{}/apps", base))
        .bearer_auth(fly_token)
        .json(&json!({
            "app_name": app_name,
            "org_slug": org_slug
        }))
        .send()
        .await
        .map_err(|e| format!("Fly.io Machines API request failed: {}", e))?;
    let st = resp.status();
    if !st.is_success() && st.as_u16() != 409 && st.as_u16() != 422 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Fly.io app provisioning failed (HTTP {}): {}",
            st, body
        ));
    }
    Ok(format!("https://{}.fly.dev", app_name))
}

/// Deploys the project to Fly.io using `flyctl` with remote Docker builders.
pub async fn run_fly_cli_deploy(
    proj_dir: &Path,
    fly_token: &str,
    app_name: &str,
    env_vars: &HashMap<String, String>,
) -> Result<String, String> {
    let fly_bin = if cfg!(target_os = "windows") {
        "flyctl"
    } else {
        "flyctl"
    };

    // Check if flyctl is installed
    let mut ver_cmd = tokio::process::Command::new(fly_bin);
    ver_cmd.arg("version");
    #[cfg(target_os = "windows")]
    ver_cmd.creation_flags(0x08000000);
    if ver_cmd.output().await.is_err() {
        return Err(
            "flyctl CLI is not installed on this machine. Install it from https://fly.io/docs/flyctl/install/ and retry — fly.toml and your Fly.io app are already prepared."
                .to_string(),
        );
    }

    // Stage environment variables as Fly secrets
    if !env_vars.is_empty() {
        let mut sec_cmd = tokio::process::Command::new(fly_bin);
        sec_cmd
            .current_dir(proj_dir)
            .env("FLY_API_TOKEN", fly_token)
            .args(["secrets", "set", "--app", app_name, "--stage"]);
        for (k, v) in env_vars {
            sec_cmd.arg(format!("{}={}", k, v));
        }
        #[cfg(target_os = "windows")]
        sec_cmd.creation_flags(0x08000000);
        let _ = tokio::time::timeout(Duration::from_secs(120), sec_cmd.output()).await;
    }

    let mut deploy_cmd = tokio::process::Command::new(fly_bin);
    deploy_cmd
        .current_dir(proj_dir)
        .env("FLY_API_TOKEN", fly_token)
        .args(["deploy", "--app", app_name, "--yes", "--remote-only"]);
    #[cfg(target_os = "windows")]
    deploy_cmd.creation_flags(0x08000000);

    let output = tokio::time::timeout(Duration::from_secs(600), deploy_cmd.output())
        .await
        .map_err(|_| "flyctl deploy timed out after 10 minutes.".to_string())?
        .map_err(|e| format!("Failed to run flyctl deploy: {}", e))?;

    if !output.status.success() {
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let tail: String = if combined.chars().count() > 1500 {
            combined
                .chars()
                .rev()
                .take(1500)
                .collect::<String>()
                .chars()
                .rev()
                .collect()
        } else {
            combined
        };
        return Err(format!(
            "flyctl deploy failed (exit {:?}):\n{}",
            output.status.code(),
            tail.trim()
        ));
    }

    Ok(format!("https://{}.fly.dev", app_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn test_sha256_hmac_base64_and_aws_sigv4_vectors() {
        // NIST SHA-256 vector for "abc"
        let digest = hex_lower(&sha256(b"abc"));
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // RFC 4231 HMAC-SHA256 test case 1
        let key = [0x0bu8; 20];
        let mac = hex_lower(&hmac_sha256(&key, b"Hi There"));
        assert_eq!(
            mac,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        // Standard RFC 4648 Base64 vector
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");

        // Deterministic AWS SigV4 authorization header
        let hdrs = sign_aws_sigv4_headers(
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
            "eu-central-1",
            "lightsail",
            "lightsail.eu-central-1.amazonaws.com",
            "Lightsail_20161128.GetInstance",
            r#"{"instanceName":"axon-app"}"#,
            "20261223T120000Z",
        );
        let auth = hdrs
            .iter()
            .find(|(k, _)| k == "Authorization")
            .map(|(_, v)| v.as_str())
            .unwrap();
        assert!(auth.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20261223/eu-central-1/lightsail/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date;x-amz-target, Signature="
        ));
        let sig_hex = auth.split("Signature=").nth(1).unwrap();
        assert_eq!(sig_hex.len(), 64);
        assert!(sig_hex.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[tokio::test]
    async fn test_aws_lightsail_vultr_and_fly_rest_against_mock_servers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{}", addr);

        let server = tokio::spawn(async move {
            for _ in 0..7 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();

                let (status, body) = if req.contains("lightsail_20161128.createinstances") {
                    ("200 OK", r#"{"operations":[{"status":"Succeeded"}]}"#)
                } else if req.contains("lightsail_20161128.openinstancepublicports") {
                    ("200 OK", r#"{"operation":{"status":"Succeeded"}}"#)
                } else if req.contains("lightsail_20161128.getinstance") {
                    ("200 OK", r#"{"instance":{"name":"axon-aws","publicIpAddress":"52.28.10.20"}}"#)
                } else if req.starts_with("post /instances ") {
                    ("202 Accepted", r#"{"instance":{"id":"vultr-1","main_ip":"0.0.0.0"}}"#)
                } else if req.starts_with("get /instances/vultr-1 ") {
                    ("200 OK", r#"{"instance":{"id":"vultr-1","main_ip":"45.76.88.99"}}"#)
                } else if req.starts_with("post /apps ") {
                    ("201 Created", r#"{"id":"fly-app-1"}"#)
                } else {
                    ("500 Internal Server Error", r#"{"error":"unexpected"}"#)
                };

                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let client = reqwest::Client::new();

        // 1. AWS Lightsail (Create + OpenPort 80 + OpenPort 443 + GetInstance = 4 requests)
        let (ls_name, ls_ip) = aws_lightsail_provision_instance_at(
            &client,
            Some(&base_url),
            "AKIA",
            "SECRET",
            "eu-central-1",
            "micro_3_0",
            "axon-aws",
            "#!/bin/bash\necho hi",
            None,
        )
        .await
        .unwrap();
        assert_eq!(ls_name, "axon-aws");
        assert_eq!(ls_ip, "52.28.10.20");

        // 2. Vultr (POST create + GET poll = 2 requests)
        let (vid, vip) = vultr_provision_instance_at(
            &client,
            &base_url,
            "vultr_tok",
            "fra",
            "vc2-1c-1gb",
            "axon-vultr",
            "#!/bin/bash\necho hi",
            None,
        )
        .await
        .unwrap();
        assert_eq!(vid, "vultr-1");
        assert_eq!(vip, "45.76.88.99");

        // 3. Fly.io Machines API (POST /apps = 1 request)
        let fly_url = fly_machines_ensure_app_at(&client, &base_url, "fly_tok", "axon-fly", "personal")
            .await
            .unwrap();
        assert_eq!(fly_url, "https://axon-fly.fly.dev");

        server.await.unwrap();

        // 4. fly.toml generation
        let dir: PathBuf = std::env::temp_dir().join(format!("axon_fly_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let note = prepare_fly_toml(&dir, "Axon Fly Demo", "fra", 3000).unwrap();
        assert!(note.contains("fly.toml"));
        let content = fs::read_to_string(dir.join("fly.toml")).unwrap();
        assert!(content.contains("app = 'axon-fly-demo'"));
        assert!(content.contains("primary_region = 'fra'"));
        assert!(content.contains("internal_port = 3000"));
        let _ = fs::remove_dir_all(&dir);
    }
}
