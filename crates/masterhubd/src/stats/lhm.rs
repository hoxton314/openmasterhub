//! Shared sensor selection for Windows WMI and LibreHardwareMonitor's local data.json.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use serde_json::Value;

#[derive(Clone, Copy)]
pub enum Sensor {
    CpuTemp,
    GpuLoad,
    GpuTemp,
}

impl Sensor {
    pub fn kind(self) -> &'static str {
        match self {
            Self::GpuLoad => "Load",
            _ => "Temperature",
        }
    }

    /// The WMI Parent and the web SensorId start with the same hardware identifier.
    pub fn select<'a>(self, rows: impl Iterator<Item = (&'a str, &'a str, f32)>) -> Option<f32> {
        let (parents, names): (&[&str], &[&str]) = match self {
            Self::CpuTemp => {
                (&["/intelcpu/", "/amdcpu/"], &["CPU Package", "Core (Tctl/Tdie)", "Core (Tctl)", "Core (Tdie)", "Package", "Core Average", "Core Max"])
            }
            _ => (&["/gpu-nvidia/", "/gpu-amd/", "/gpu-intel/", "/nvidiagpu/", "/atigpu/"], &["GPU Core"]),
        };
        let (_, _, value) = rows
            .filter(|(_, id, v)| v.is_finite() && parents.iter().any(|p| id.starts_with(p)))
            .min_by_key(|(name, _, _)| names.iter().position(|n| n == name).unwrap_or(names.len()))?;
        Some(if matches!(self, Self::GpuLoad) { value / 100.0 } else { value })
    }
}

fn number(value: &Value) -> Option<f32> {
    if let Some(n) = value.as_f64() {
        return Some(n as f32);
    }
    let text = value.as_str()?.trim();
    let digits = text.strip_suffix("°C").or_else(|| text.strip_suffix("°F")).or_else(|| text.strip_suffix('%')).unwrap_or(text);
    let n: f32 = digits.trim().replace(',', ".").parse().ok()?;
    n.is_finite().then_some(if text.ends_with("°F") { (n - 32.0) / 1.8 } else { n })
}

type Readings = [Option<f32>; 3];

fn readings(root: &Value) -> Readings {
    fn visit<'a>(node: &'a Value, rows: &mut Vec<(&'a str, &'a str, &'a str, f32)>) {
        if let (Some(kind), Some(id), Some(name)) = (node["Type"].as_str(), node["SensorId"].as_str(), node["Text"].as_str())
            && matches!(kind, "Temperature" | "Load")
            && let Some(v) = number(&node["RawValue"]).or_else(|| number(&node["Value"]))
        {
            rows.push((kind, name, id, v));
        }
        if let Some(children) = node["Children"].as_array() {
            for child in children {
                visit(child, rows);
            }
        }
    }
    let mut rows = Vec::new();
    visit(root, &mut rows);
    [Sensor::CpuTemp, Sensor::GpuLoad, Sensor::GpuTemp].map(|s| s.select(rows.iter().filter(|r| r.0 == s.kind()).map(|&(_, name, id, v)| (name, id, v))))
}

/// LHM sends a Content-Length and an uncompressed body unless gzip was requested.
fn fetch(addr: SocketAddr) -> Option<Readings> {
    const TIMEOUT: Duration = Duration::from_millis(500);
    const LIMIT: usize = 4 << 20;
    let deadline = Instant::now() + TIMEOUT;
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    write!(stream, "GET /data.json HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n").ok()?;
    let mut response = Vec::new();
    let mut buf = [0; 8192];
    loop {
        stream.set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?)).ok()?;
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        if response.len() + n > LIMIT {
            return None;
        }
        response.extend_from_slice(&buf[..n]);
    }
    let (headers, body) = std::str::from_utf8(&response).ok()?.split_once("\r\n\r\n")?;
    if headers.lines().next()?.split_whitespace().nth(1)? != "200" {
        return None;
    }
    Some(readings(&serde_json::from_str(body).ok()?))
}

struct Poller {
    request: std::sync::mpsc::Sender<()>,
    result: std::sync::mpsc::Receiver<Readings>,
}

impl Poller {
    fn start(addr: SocketAddr) -> Option<Self> {
        let (request, rx) = std::sync::mpsc::channel();
        let (tx, result) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("lhm".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    if tx.send(fetch(addr).unwrap_or_default()).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { request, result })
    }
}

#[derive(Default)]
pub struct Web {
    poller: Option<Poller>,
    pending: bool,
    next: Option<Instant>,
    values: Readings,
}

impl Web {
    /// Share a single request across widgets. Leave slow connections to the background thread.
    pub fn read(&mut self, sensor: Sensor) -> Option<f32> {
        if self.poller.is_none() {
            self.poller = Poller::start(([127, 0, 0, 1], 8085).into());
        }
        let poller = self.poller.as_ref()?;
        let mut wait = Duration::ZERO;
        if !self.pending && self.next.is_none_or(|t| Instant::now() >= t) {
            poller.request.send(()).ok()?;
            self.pending = true;
            self.next = Some(Instant::now() + Duration::from_millis(750));
            wait = Duration::from_millis(15);
        }
        if self.pending
            && let Ok(values) = poller.result.recv_timeout(wait)
        {
            self.pending = false;
            self.values = values;
            if self.values.iter().all(Option::is_none) {
                self.next = Some(Instant::now() + Duration::from_secs(5));
            }
        }
        self.values[sensor as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sensor_priorities_units_and_missing_values() {
        let tree = json!({"Children": [{"Children": [
            {"SensorId":"/hdd/0/temperature/0","Type":"Temperature","Text":"CPU Package","Value":"95 °C"},
            {"SensorId":"/amdcpu/0/temperature/0","Type":"Temperature","Text":"Core Max","Value":"60 °C"},
            {"SensorId":"/amdcpu/0/temperature/1","Type":"Temperature","Text":"Core (Tctl/Tdie)","RawValue":"52,5 °C","Value":"126.5 °F"},
            {"SensorId":"/gpu-amd/0/load/0","Type":"Load","Text":"GPU Core","Value":"37,5 %"},
            {"SensorId":"/gpu-amd/0/temperature/0","Type":"Temperature","Text":"GPU Core","Value":"122 °F"}
        ]}]});
        assert_eq!(readings(&tree), [Some(52.5), Some(0.375), Some(50.0)]);
        assert_eq!(readings(&json!({"SensorId":"/intelcpu/0/temperature/0","Type":"Temperature","Text":"CPU Package","Value":"-"})), [None; 3]);
        assert_eq!(Sensor::CpuTemp.select([("CPU Package", "/intelcpu/0", f32::NAN)].into_iter()), None);
    }

    #[test]
    fn shares_one_local_response_and_clears_failed_readings() {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut web = Web { poller: Poller::start(listener.local_addr().unwrap()), ..Web::default() };
        let server = std::thread::spawn(move || {
            for status in ["200 OK", "503 Unavailable"] {
                let (mut client, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&client).lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), "GET /data.json HTTP/1.0");
                assert!(lines.any(|l| l.is_empty()));
                let body = json!({"Children":[
                    {"SensorId":"/intelcpu/0/temperature/0","Type":"Temperature","Text":"CPU Package","RawValue":47},
                    {"SensorId":"/gpu-nvidia/0/load/0","Type":"Load","Text":"GPU Core","Value":"50 %"}
                ]})
                .to_string();
                write!(client, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let sample = |web: &mut Web| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let v = web.read(Sensor::CpuTemp);
                if !web.pending {
                    return v;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert_eq!(sample(&mut web), Some(47.0));
        assert_eq!(web.read(Sensor::GpuLoad), Some(0.5));
        assert!(!web.pending);
        web.next = None;
        assert_eq!(sample(&mut web), None);
        assert_eq!(web.read(Sensor::GpuLoad), None);
        server.join().unwrap();
    }
}
