//! The AI finish sends nothing until the person has said yes, one yes sends one photo, and what goes
//! is the photo, the sketch and the lamps in words. A stand-in service on this computer answers; no
//! test reaches a real one.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, MutexGuard};

use super::*;
use crate::cmd::finish_ai::TEST_THREAD_DIR;

/// The yes is the app's, so the tests that give or use one take turns.
static TURN: Mutex<()> = Mutex::new(());

pub(crate) fn turn() -> MutexGuard<'static, ()> {
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    take_allowed();
    turn
}

fn plain(w: usize, h: usize) -> Picture {
    (vec![[0.5, 0.25, 0.75, 1.0]; w * h], (w, h))
}

/// A service named "Stand-in" with the one model `model`, chosen for AI finish, that answers every
/// request with a 48 × 32 picture. Returns the requests it got.
pub(crate) fn stand_in(model: &str) -> Arc<Mutex<Vec<String>>> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let got = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&got);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut data, mut part) = (Vec::new(), [0u8; 65536]);
            loop {
                let n = stream.read(&mut part).unwrap();
                data.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&data);
                let length = |head: &str| head.to_lowercase().split("content-length: ").nth(1).and_then(|l| l.split("\r\n").next().unwrap().parse().ok());
                let head = data.windows(4).position(|w| w == b"\r\n\r\n");
                if n == 0 || head.is_some_and(|end| data.len() - end - 4 >= length(&text).unwrap_or(0usize)) {
                    break;
                }
            }
            requests.lock().unwrap().push(String::from_utf8_lossy(&data).into_owned());
            let picture = craft_ai_core::payload::base64_encode(&encode(&plain(48, 32).0, 48, 32).unwrap());
            let body = json!({"data": [{"b64_json": picture}]}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap().keep();
    let shared = craft_ai_native::shared::SharedStore::new(dir.join("connections.json"));
    // A key makes it a paid service to the app, although it runs on this computer.
    let store = json!({
        "schema_version": craft_ai_core::StoreFile::default().schema_version,
        "connections": [{
            "id": "stand-in", "label": "Stand-in", "provider": "openai", "endpoint": format!("http://127.0.0.1:{port}/v1"),
            "locality": "local", "auth": {"kind": "api_key", "secret": "stand-in"}, "billing": "metered",
            "models": [{"id": model, "label": model, "capabilities": [{"capability": "image.edit", "accepts": {"prompt": 1, "source": 1, "reference": 15}}]}],
        }],
        "defaults": [{"role": TOOL, "connection": "stand-in", "model": model}],
    });
    shared.replace(&serde_json::from_value(store).unwrap()).unwrap();
    TEST_THREAD_DIR.set(Some(dir));
    got
}

const ONE_LAMP: [Lamp; 1] = [Lamp { x: -0.1, y: 0.5, height: 0.5, color: [1.0, 0.7, 0.4], power: 1.0, size: 0.05 }];

#[test]
fn nothing_is_sent_until_the_person_says_yes() {
    let _turn = turn();
    let got = stand_in("gpt-image-2.6-sunburst");
    let ask = ask().unwrap().expect("a service with a key is asked about");
    assert_eq!((ask.service.as_str(), ask.model.as_str()), ("Stand-in", "gpt-image-2.6-sunburst"));
    assert!(ask.address.contains("127.0.0.1"), "{}", ask.address);
    for why in [ready(&take_allowed()).unwrap_err(), relight(&plain(48, 32), &plain(48, 32), &ONE_LAMP, false, &take_allowed()).unwrap_err()] {
        assert!(why.contains("Stand-in") && why.contains("your yes"), "{why}");
    }
    assert!(got.lock().unwrap().is_empty(), "nothing went out");
}

#[test]
fn one_yes_sends_one_photo() {
    let _turn = turn();
    let got = stand_in("gpt-image-2.6-sunburst");
    allow_once(&ask().unwrap().unwrap()).unwrap();
    let allowed = take_allowed();
    ready(&allowed).unwrap();
    let (answer, size) = relight(&plain(96, 64), &plain(48, 32), &ONE_LAMP, false, &allowed).unwrap();
    assert_eq!((size, answer.len()), ((48, 32), 48 * 32), "the answer keeps the size the model chose");
    assert_eq!(got.lock().unwrap().len(), 1);
    assert!(ready(&take_allowed()).is_err(), "the yes is used up");
}

#[test]
fn a_yes_to_one_model_does_not_cover_another() {
    let _turn = turn();
    let _first = stand_in("gpt-image-2.6-sunburst");
    let asked = ask().unwrap().unwrap();
    let got = stand_in("gpt-image-1");
    assert!(allow_once(&asked).unwrap_err().contains("changed"));
    assert!(ready(&take_allowed()).is_err());
    allow_once(&ask().unwrap().unwrap()).unwrap();
    withdraw();
    assert!(ready(&take_allowed()).is_err() && got.lock().unwrap().is_empty(), "nor does one taken back");
}

#[test]
fn the_photo_goes_with_its_sketch_the_lamps_and_the_options_the_model_takes() {
    let _turn = turn();
    let got = stand_in("gpt-image-2.6-sunburst");
    allow_once(&ask().unwrap().unwrap()).unwrap();
    relight(&plain(96, 64), &plain(48, 32), &ONE_LAMP, false, &take_allowed()).unwrap();
    let request = got.lock().unwrap()[0].clone();
    assert!(request.starts_with("POST /v1/images/edits "), "{}", request.lines().next().unwrap());
    assert_eq!(request.matches("PNG\r\n").count(), 2, "the photo and the sketch");
    assert!(request.contains("a warm lamp just outside the frame on the left, about halfway up"));
    for (name, value) in [("quality", "medium"), ("complexity", "low"), ("size", &answer_size(96, 64))] {
        assert!(request.contains(&format!("name=\"{name}\"\r\n\r\n{value}\r\n")), "{name} is {value}");
    }
}

#[test]
fn the_model_is_asked_to_leave_reflections_out_only_when_wanted() {
    let (kept, dropped) = (instruction(&ONE_LAMP, false), instruction(&ONE_LAMP, true));
    assert!(!kept.contains("reflections") && kept.contains(" Do not add, remove,"));
    assert!(dropped.contains("Remove every one of them") && dropped.contains(" Apart from those reflections, do not add, remove,"));
}

#[test]
fn other_models_get_no_options_they_may_not_know() {
    assert!(options("flux.2-klein", 96, 64).is_empty());
    assert_eq!(options("gpt-image-1", 96, 64), [("quality", json!("medium"))]);
}

#[test]
fn the_size_asked_for_keeps_the_shape_within_what_the_service_takes() {
    for (w, h) in [(4000, 3000), (3000, 4000), (1000, 1000), (6000, 400), (100, 9000)] {
        let size = answer_size(w, h);
        let (a, b) = size.split_once('x').map(|(a, b)| (a.parse::<f64>().unwrap(), b.parse::<f64>().unwrap())).unwrap();
        assert!(a % 16.0 == 0.0 && b % 16.0 == 0.0, "{size}");
        assert!((655_360.0..=1_000_000.0).contains(&(a * b)), "{size}");
        assert!((1.0 / 3.0..=3.0).contains(&(a / b)), "{size}");
    }
}

#[test]
fn lamps_are_told_in_words() {
    let lamp = |x: f32, y: f32, color: [f32; 3], power: f32| Lamp { x, y, height: 0.5, color, power, size: 0.05 };
    let white = [1.0; 3];
    assert_eq!(lamp_in_words(&lamp(1.1, 0.1, white, 2.0)), "a bright neutral white lamp just outside the frame on the right, near the top");
    assert_eq!(lamp_in_words(&lamp(0.5, -0.1, [0.05, 0.1, 1.0], 0.3)), "a dim blue lamp just above the frame, in the middle");
    assert_eq!(lamp_in_words(&lamp(0.1, 0.9, [1.0, 0.0, 0.0], 1.0)), "a red lamp inside the picture on the left, near the bottom");
    let two = instruction(&[lamp(0.5, 0.5, white, 1.0), lamp(0.5, 0.5, white, 0.0), lamp(1.1, 0.5, white, 1.0)], false);
    assert_eq!(two.matches("neutral white lamp").count(), 2, "a lamp that is off is left out");
}
