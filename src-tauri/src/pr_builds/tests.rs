use std::cell::{Cell, RefCell};

use serde_json::Value;

use super::crypto::tests::{sample, zipped};
use super::*;
use crate::credentials::tests::MemoryVault;

type Answer = std::result::Result<Response, Failure>;

/// Responde com o que o teste mandar e anota os pedidos. Esperas não esperam.
struct Fake {
    answer: Box<dyn Fn(&Request) -> Answer>,
    sent: RefCell<Vec<(Method, String, bool)>>,
    waits: RefCell<Vec<u64>>,
    /// Fim do endereço cuja resposta demora, para algo acontecer no meio.
    slow: Cell<Option<&'static str>>,
}

impl Transport for Fake {
    async fn send(&self, request: Request) -> Answer {
        self.sent.borrow_mut().push((
            request.method.clone(),
            request.url.clone(),
            request.token.is_some(),
        ));
        if self
            .slow
            .get()
            .is_some_and(|end| request.url.ends_with(end))
        {
            // Cede a vez uma vez.
            let mut yielded = false;
            std::future::poll_fn(|context| {
                if yielded {
                    return std::task::Poll::Ready(());
                }
                yielded = true;
                context.waker().wake_by_ref();
                std::task::Poll::Pending
            })
            .await;
        }
        (self.answer)(&request)
    }

    async fn wait(&self, time: Duration) {
        self.waits.borrow_mut().push(time.as_secs());
    }
}

type Test = Service<Fake, MemoryVault>;

fn answer(status: u16, body: impl ToString) -> Answer {
    Ok(Response {
        status,
        location: None,
        body: body.to_string().into_bytes(),
    })
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tauri::async_runtime::block_on(future)
}

const HEAD: &str = "1111111111111111111111111111111111111111";
const COMMIT: &str = "abc1234";

/// Um app de teste na develop, logado, com a build da pasta em duas partes.
fn service(dir: &Path, running: Option<u32>, reply: impl Fn(&Request) -> Answer + 'static) -> Test {
    let folder = dir.join("builds");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("1"), "abc").unwrap();
    std::fs::write(folder.join("2"), "def").unwrap();
    let manifest = json!({
        "build": COMMIT,
        "sha256": local_build::sha256_hex(b"abcdef"),
        "parts": ["1", "2"],
    });
    std::fs::write(folder.join("build.json"), manifest.to_string()).unwrap();
    let service = Service::with(
        Fake {
            answer: Box::new(reply),
            sent: RefCell::default(),
            waits: RefCell::default(),
            slow: Cell::default(),
        },
        MemoryVault::default(),
        dir.join("pr-teste"),
        folder,
        true,
        running,
        false,
        COMMIT,
        "cliente",
    );
    service
        .store(&Tokens {
            access_token: "curto".into(),
            refresh_token: Some("outro".into()),
            expires_at: Some(now() + 3600),
        })
        .unwrap();
    service
}

fn message<T>(result: Result<T>) -> String {
    match result {
        Ok(_) => panic!("deveria falhar"),
        Err(e) => e.to_string(),
    }
}

fn pull(number: u32, author: u64, login: &str, head_repo: Option<u64>) -> Value {
    json!({
        "number": number,
        "state": "open",
        "title": format!("PR {number}"),
        "draft": false,
        "updated_at": "2026-12-30T00:00:00Z",
        "mergeable": true,
        "user": { "id": author, "login": login },
        "head": { "ref": "feature/x", "sha": HEAD, "repo": head_repo.map(|id| json!({ "id": id })) },
        "base": { "ref": "develop", "repo": { "id": 1 } },
    })
}

fn pulls() -> Vec<Value> {
    vec![
        pull(36, OWNER_ID, "Collombaro", Some(1)),
        pull(31, 5, "outra", Some(2)),
        pull(32, 6, "Collombaro", Some(1)),
        pull(33, OWNER_ID, "Collombaro", Some(3)),
        pull(34, OWNER_ID, "Collombaro", None),
    ]
}

/// O GitHub com o PR 36 como `mine` e um disparo que dá certo.
fn github(mine: Value) -> impl Fn(&Request) -> Answer {
    move |request| {
        if request.url.ends_with("/user") {
            answer(200, json!({ "id": OWNER_ID }))
        } else if request.url.ends_with("/pulls/36") {
            answer(200, &mine)
        } else if request.url.ends_with("/dispatches") {
            answer(200, json!({ "workflow_run_id": 7 }))
        } else {
            answer(404, "{}")
        }
    }
}

fn dispatched(service: &Test) -> bool {
    let sent = service.net.sent.borrow();
    sent.iter().any(|(_, url, _)| url.ends_with("/dispatches"))
}

fn has_key(service: &Test) -> bool {
    service.vault.get(BUILD_KEY).unwrap().is_some()
}

#[test]
fn reads_the_pr_of_the_build() {
    assert_eq!(parse_pr(Some("36")), Some(36));
    for value in [None, Some(""), Some("0"), Some("x")] {
        assert_eq!(parse_pr(value), None, "{value:?}");
    }
}

#[test]
fn public_version_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = service(dir.path(), None, |_| panic!("sem rede"));
    service.test_app = false;
    let state = serde_json::to_value(service.state().unwrap()).unwrap();
    assert_eq!(state["available"], false);
    assert_eq!(state["login"], "out");
    assert_eq!(state["build"], Value::Null);
    assert_eq!(message(run(service.request(36, Some(HEAD)))), ONLY_TEST);
    assert_eq!(message(run(service.list())), ONLY_TEST);
    assert_eq!(message(run(service.login())), ONLY_TEST);
    assert!(service.resume().is_none());
    assert!(!dir.path().join("pr-teste").exists());
}

/// A build do PR 36, com o instalador da develop de onde se veio.
fn pr_build(dir: &Path, reply: impl Fn(&Request) -> Answer + 'static) -> Test {
    let service = service(dir, Some(36), reply);
    std::fs::write(service.folder.join(files::RETURN_FILE), "develop").unwrap();
    let saved = files::Saved {
        back: Some(files::Return {
            commit: "fff0000".into(),
            sha256: local_build::sha256_hex(b"develop"),
        }),
        ..files::Saved::default()
    };
    files::save(&service.root, &saved).unwrap();
    service
}

#[test]
fn pr_build_refuses_other_prs() {
    let dir = tempfile::tempdir().unwrap();
    let service = pr_build(dir.path(), |_| panic!("sem rede"));
    let state = service.state().unwrap();
    assert_eq!(state.running, Some(36));
    assert_eq!(state.login, Login::In);
    assert_eq!(message(run(service.list())), BACK_FIRST);
    for number in [0, 41] {
        assert_eq!(message(run(service.request(number, None))), BACK_FIRST);
        pending(&service, number, now());
        assert!(service.resume().is_none());
        let mut saved = files::load(&service.root);
        saved.pending.as_mut().unwrap().ready = true;
        files::save(&service.root, &saved).unwrap();
        let refused = service.open_pending(|_| panic!("não instala"));
        assert_eq!(message(refused), BACK_FIRST);
    }
}

#[test]
fn pr_build_installs_the_same_pr_again() {
    let dir = tempfile::tempdir().unwrap();
    let reply = github(pull(36, OWNER_ID, "Collombaro", Some(1)));
    let service = pr_build(dir.path(), move |request| {
        if let Body::Json(body) = &request.body {
            // Sem o commit da tela, compila o mais novo que o GitHub informou.
            assert_eq!(body["inputs"]["pr"], "36");
            assert_eq!(body["inputs"]["head_sha"], HEAD);
        }
        reply(request)
    });
    assert_eq!(run(service.request(36, None)).unwrap(), 7);
    assert_eq!(service.resume(), Some(7));

    let mut saved = files::load(&service.root);
    saved.pending.as_mut().unwrap().ready = true;
    files::save(&service.root, &saved).unwrap();
    std::fs::write(service.root.join(files::INSTALLER), "do pr").unwrap();
    service.open_pending(|_| Ok(())).unwrap();
    // A volta continua sendo a develop, nunca a build do PR.
    let back = files::load(&service.root).back.unwrap();
    assert_eq!(back.commit, "fff0000");
    let file = service.folder.join(files::RETURN_FILE);
    assert_eq!(std::fs::read(file).unwrap(), b"develop");
}

#[test]
fn pr_build_needs_the_develop_installer() {
    let dir = tempfile::tempdir().unwrap();
    let service = pr_build(
        dir.path(),
        github(pull(36, OWNER_ID, "Collombaro", Some(1))),
    );
    std::fs::write(service.folder.join(files::RETURN_FILE), "outra").unwrap();
    assert_eq!(message(run(service.request(36, None))), RETURN_GONE);
    assert!(!dispatched(&service) && !has_key(&service));
}

#[test]
fn pr_build_says_when_the_pr_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut closed = pull(36, OWNER_ID, "Collombaro", Some(1));
    closed["state"] = json!("closed");
    let service = pr_build(dir.path(), github(closed));
    assert_eq!(message(run(service.request(36, None))), CLOSED_HERE);
    assert!(!dispatched(&service));

    let mut moved = pull(36, OWNER_ID, "Collombaro", Some(1));
    moved["base"]["ref"] = json!("main");
    let service = pr_build(dir.path(), github(moved));
    assert_eq!(message(run(service.request(36, None))), CHANGED_HERE);
}

#[test]
fn going_back_drops_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let service = pr_build(
        dir.path(),
        github(pull(36, OWNER_ID, "Collombaro", Some(1))),
    );
    run(service.request(36, None)).unwrap();
    // Se o instalador não abre, o pedido continua.
    assert!(service.open_return(|_| Err(action("não abriu"))).is_err());
    assert_eq!(service.resume(), Some(7));
    service.open_return(|_| Ok(())).unwrap();
    assert!(service.resume().is_none());
    assert!(!has_key(&service));
    assert!(files::load(&service.root).back.is_some());
}

#[test]
fn a_folder_build_drops_the_request_only_in_a_pr() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = pr_build(dir.path(), |_| panic!("sem rede"));
    pending(&service, 36, now());
    let requesting = service.requesting.try_lock().unwrap();
    assert_eq!(message(service.open_develop(|| panic!("não abre"))), BUSY);
    drop(requesting);
    service.running = None;
    service.open_develop(|| Ok(())).unwrap();
    assert_eq!(service.resume(), Some(7));
    service.running = Some(36);
    service.open_develop(|| Ok(())).unwrap();
    assert!(files::load(&service.root).pending.is_none());
    assert!(!has_key(&service));
}

#[test]
fn a_vault_failure_keeps_the_way_back_on_screen() {
    struct Broken;
    impl Vault for Broken {
        fn set(&self, _: &str, _: &[u8]) -> Result<()> {
            Err(action("cofre"))
        }
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>> {
            Err(action("cofre"))
        }
        fn delete(&self, _: &str) -> Result<()> {
            Err(action("cofre"))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut service = Service::with(
        Web,
        Broken,
        dir.path().join("pr-teste"),
        dir.path().into(),
        true,
        Some(36),
        false,
        COMMIT,
        "cliente",
    );
    let state = service.state().unwrap();
    assert_eq!((state.running, state.login), (Some(36), Login::Out));
    service.running = None;
    assert!(service.state().is_err());
}

#[test]
fn needs_the_client_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = service(dir.path(), None, |_| panic!("sem rede"));
    service.client_id = "";
    assert_eq!(message(run(service.login())), NOT_REGISTERED);
    assert_eq!(message(run(service.list())), NOT_REGISTERED);
    assert_eq!(
        message(run(service.request(36, Some(HEAD)))),
        NOT_REGISTERED
    );
}

#[test]
fn reads_the_device_flow_answers() {
    let read = |body: &str| github::grant(body.as_bytes(), 100).unwrap();
    assert!(matches!(
        read(r#"{"error":"authorization_pending"}"#),
        Grant::Pending
    ));
    assert!(matches!(read(r#"{"error":"slow_down"}"#), Grant::SlowDown));
    assert!(matches!(
        read(r#"{"error":"expired_token"}"#),
        Grant::Expired
    ));
    assert!(matches!(
        read(r#"{"error":"access_denied"}"#),
        Grant::Denied
    ));
    let Grant::Granted(tokens) = read(r#"{"access_token":"a","refresh_token":"r","expires_in":8}"#)
    else {
        panic!("sucesso");
    };
    assert_eq!(tokens.expires_at, Some(108));
}

/// Faz o login inteiro com as respostas de `access_token` em ordem.
fn log_in(user: u64, replies: &'static [&'static str]) -> (Test, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let next = Cell::new(0);
    let service = service(dir.path(), None, move |request| {
        if request.url.ends_with("/device/code") {
            answer(
                200,
                json!({ "device_code": "d", "user_code": "ABCD-1234", "expires_in": 900, "interval": 5 }),
            )
        } else if request.url.ends_with("/access_token") {
            next.set(next.get() + 1);
            answer(200, replies[next.get() - 1])
        } else {
            answer(200, json!({ "id": user }))
        }
    });
    credentials::delete(&service.vault, TOKENS).unwrap();
    let wait = run(service.login()).unwrap().unwrap();
    let state = service.state().unwrap();
    assert_eq!(state.login, Login::Waiting);
    assert_eq!(state.login_code.as_deref(), Some("ABCD-1234"));
    run(service.wait_login(wait));
    (service, dir)
}

const GRANTED: &str = r#"{"access_token":"curto","refresh_token":"outro","expires_in":28800}"#;

#[test]
fn logs_in_after_waiting() {
    let (service, _dir) = log_in(
        OWNER_ID,
        &[
            r#"{"error":"authorization_pending"}"#,
            r#"{"error":"slow_down"}"#,
            GRANTED,
        ],
    );
    assert_eq!(*service.net.waits.borrow(), [5, 5, 10]);
    assert_eq!(service.state().unwrap().login, Login::In);
}

#[test]
fn login_refusals_keep_nothing() {
    for (user, reply, expected) in [
        (169511978, &[GRANTED], NOT_OWNER),
        (OWNER_ID, &[r#"{"error":"expired_token"}"#], CODE_EXPIRED),
        (OWNER_ID, &[r#"{"error":"access_denied"}"#], LOGIN_DENIED),
    ] {
        let (service, _dir) = log_in(user, reply);
        let state = service.state().unwrap();
        assert_eq!(state.login, Login::Out);
        assert_eq!(state.error.as_deref(), Some(expected));
        assert!(service.vault.get(TOKENS).unwrap().is_none());
    }
}

#[test]
fn logout_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, |request| {
        assert!(request.url.ends_with("/device/code"), "não consulta mais");
        answer(
            200,
            json!({ "device_code": "d", "user_code": "ABCD-1234", "expires_in": 900, "interval": 5 }),
        )
    });
    let wait = run(service.login()).unwrap().unwrap();
    run(service.logout()).unwrap();
    run(service.wait_login(wait));
    assert!(service.vault.get(TOKENS).unwrap().is_none());
    assert_eq!(service.state().unwrap().login, Login::Out);
}

#[test]
fn renews_before_expiring() {
    let expiring = Tokens {
        access_token: "velho".into(),
        refresh_token: Some("outro".into()),
        expires_at: Some(now() + 60),
    };
    let dir = tempfile::tempdir().unwrap();
    let ok = service(dir.path(), None, |_| answer(200, GRANTED));
    ok.store(&expiring).unwrap();
    assert_eq!(run(ok.token()).unwrap(), "curto");
    assert_eq!(run(ok.token()).unwrap(), "curto");
    assert_eq!(ok.net.sent.borrow().len(), 1);

    let refused = service(dir.path(), None, |_| {
        answer(200, r#"{"error":"bad_refresh_token"}"#)
    });
    refused.store(&expiring).unwrap();
    assert_eq!(message(run(refused.token())), LOG_IN_AGAIN);
    assert!(refused.vault.get(TOKENS).unwrap().is_none());

    let offline = service(dir.path(), None, |_| Err(Failure::Network));
    offline.store(&expiring).unwrap();
    assert_eq!(message(run(offline.token())), NO_ANSWER);
    assert!(offline.vault.get(TOKENS).unwrap().is_some());

    let unauthorized = service(dir.path(), None, |_| answer(401, "{}"));
    assert_eq!(message(run(unauthorized.list())), LOG_IN_AGAIN);
    assert!(unauthorized.vault.get(TOKENS).unwrap().is_none());
}

#[test]
fn only_the_owner_prs() {
    let dir = tempfile::tempdir().unwrap();
    let all = service(dir.path(), None, |_| answer(200, Value::Array(pulls())));
    let list = run(all.list()).unwrap();
    assert_eq!(list.iter().map(|p| p.number).collect::<Vec<_>>(), [36]);

    for other in pulls().into_iter().skip(1) {
        let mut other = other;
        other["number"] = json!(36);
        let service = service(dir.path(), None, github(other));
        assert_eq!(message(run(service.request(36, Some(HEAD)))), NOT_YOURS);
        assert!(!dispatched(&service));
        assert!(!has_key(&service));
    }
}

#[test]
fn checks_the_pr_before_asking() {
    let mine = || pull(36, OWNER_ID, "Collombaro", Some(1));
    let cases: [(&str, Value, &str); 5] = [
        ("/state", json!("closed"), CLOSED),
        ("/head/sha", json!("2222"), CHANGED),
        ("/base/ref", json!("main"), CHANGED),
        ("/mergeable", json!(false), CONFLICT),
        ("/mergeable", Value::Null, CHECKING),
    ];
    for (field, value, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let mut changed = mine();
        *changed.pointer_mut(field).unwrap() = value;
        let service = service(dir.path(), None, github(changed));
        assert_eq!(message(run(service.request(36, Some(HEAD)))), expected);
        assert!(!dispatched(&service) && !has_key(&service));
        if expected == CHECKING {
            assert_eq!(*service.net.waits.borrow(), [2, 2, 2, 2]);
        }
    }
}

#[test]
fn network_errors_and_a_refused_dispatch_leave_no_key() {
    for broken in ["/user", "/pulls/36", "/dispatches"] {
        let dir = tempfile::tempdir().unwrap();
        let reply = github(pull(36, OWNER_ID, "Collombaro", Some(1)));
        let service = service(dir.path(), None, move |request| {
            if request.url.ends_with(broken) {
                Err(Failure::Network)
            } else {
                reply(request)
            }
        });
        assert_eq!(message(run(service.request(36, Some(HEAD)))), NO_ANSWER);
        assert_eq!(dispatched(&service), broken == "/dispatches");
        assert!(!has_key(&service));
        assert!(files::load(&service.root).pending.is_none());
    }
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, |request| {
        if request.url.ends_with("/user") {
            answer(200, json!({ "id": OWNER_ID }))
        } else {
            answer(404, "{}")
        }
    });
    assert_eq!(message(run(service.request(0, Some(HEAD)))), REFUSED);
    assert!(!has_key(&service));
}

#[test]
fn one_request_at_a_time_and_cancel_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(
        dir.path(),
        None,
        github(pull(36, OWNER_ID, "Collombaro", Some(1))),
    );
    assert_eq!(run(service.request(36, Some(HEAD))).unwrap(), 7);
    assert!(has_key(&service));
    assert_eq!(message(run(service.request(0, Some(HEAD)))), BUSY);
    assert_eq!(
        service.page("run", 0).unwrap().unwrap(),
        "https://github.com/Collombaro/arcadia/actions/runs/7"
    );
    // O cancelamento vale mesmo com o GitHub recusando.
    run(service.cancel()).unwrap();
    assert!(!has_key(&service));
    assert!(service.state().unwrap().build.is_none());
    run(service.follow(7, || panic!("cancelado não instala")));
}

#[test]
fn cancel_during_a_dispatch_leaves_the_new_request_whole() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(
        dir.path(),
        None,
        github(pull(36, OWNER_ID, "Collombaro", Some(1))),
    );
    service.memory().failed = Some(Failed {
        number: 36,
        title: "antiga".into(),
        run_id: 1,
        error: BUILD_FAILED,
    });
    service.net.slow.set(Some("/dispatches"));
    let (requested, ()) = run(futures_util::future::join(
        service.request(36, Some(HEAD)),
        async {
            // O disparo já saiu e o pedido ainda não foi gravado.
            assert!(dispatched(&service));
            assert!(files::load(&service.root).pending.is_none());
            service.cancel().await.unwrap();
        },
    ));
    assert_eq!(requested.unwrap(), 7);
    assert!(has_key(&service));
    assert_eq!(files::load(&service.root).pending.unwrap().run_id, 7);
    let sent = service.net.sent.borrow();
    assert!(!sent.iter().any(|(_, url, _)| url.ends_with("/cancel")));
}

/// Um GitHub com a execução terminada e o `build.enc` do exemplo no artefato.
fn finished(conclusion: &'static str) -> impl Fn(&Request) -> Answer {
    let s = sample();
    let zip = zipped(&[("build.enc", &s.encrypted)]);
    move |request| {
        let url = &request.url;
        if url.ends_with("/runs/7") {
            answer(
                200,
                json!({ "status": "completed", "conclusion": conclusion }),
            )
        } else if url.ends_with("/artifacts") {
            let name = format!("arcadia-teste-{}", s.sha);
            answer(
                200,
                json!({ "artifacts": [{ "id": 9, "name": name, "size_in_bytes": 500 }] }),
            )
        } else if url.ends_with("/artifacts/9/zip") {
            Ok(Response {
                status: 302,
                location: Some("https://exemplo.invalid/zip".into()),
                body: Vec::new(),
            })
        } else {
            assert!(request.token.is_none(), "o token não sai do GitHub");
            Ok(Response {
                status: 200,
                location: None,
                body: zip.clone(),
            })
        }
    }
}

/// Um pedido em andamento, com a chave do exemplo.
fn pending(service: &Test, number: u32, requested_at: u64) {
    let key = STANDARD.encode(sample().private);
    credentials::save(&service.vault, BUILD_KEY, &key).unwrap();
    let saved = files::Saved {
        pending: Some(Pending {
            number,
            title: "título".into(),
            run_id: 7,
            requested_at,
            ..Pending::default()
        }),
        ..files::Saved::default()
    };
    files::save(&service.root, &saved).unwrap();
}

#[test]
fn downloads_and_drops_the_key_before_installing() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, finished("success"));
    pending(&service, 36, now());
    let called = Cell::new(false);
    run(service.follow(7, || {
        called.set(true);
        assert!(!has_key(&service));
        Err(action("Espere o download terminar."))
    }));
    assert!(called.get());
    let installer = std::fs::read(service.root.join(files::INSTALLER)).unwrap();
    assert_eq!(installer, b"instalador de teste");
    let build = service.state().unwrap().build.unwrap();
    assert!(matches!(build.phase, Phase::Ready));
    assert_eq!(build.error.as_deref(), Some("Espere o download terminar."));
    // Reaberto, continua pronto e não se instala sozinho.
    assert!(service.resume().is_none());

    // Se o instalador não abre, o pedido continua.
    assert!(service.open_pending(|_| Err(action("não abriu"))).is_err());
    assert!(service.ready().unwrap());
    service.open_pending(|_| Ok(())).unwrap();
    assert!(!service.ready().unwrap());
    assert!(service.resume().is_none());
    assert!(!service.root.join(files::INSTALLER).exists());
}

#[test]
fn installing_a_pr_renews_the_way_back() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, |_| panic!("sem rede"));
    // O pedido foi feito numa develop, e outra foi instalada antes de instalar o PR.
    let old = files::Return {
        commit: "fff0000".into(),
        sha256: local_build::sha256_hex(b"velha"),
    };
    let saved = files::Saved {
        back: Some(old),
        pending: Some(Pending {
            number: 36,
            ready: true,
            ..Pending::default()
        }),
        ..files::Saved::default()
    };
    files::save(&service.root, &saved).unwrap();
    std::fs::write(service.root.join(files::INSTALLER), "do pr").unwrap();
    let file = service.folder.join(files::RETURN_FILE);
    std::fs::write(&file, "velha").unwrap();

    // Sem a build da que está rodando, não instala e o pedido continua.
    let manifest = service.folder.join("build.json");
    let text = std::fs::read(&manifest).unwrap();
    std::fs::remove_file(&manifest).unwrap();
    let refused = service.open_pending(|_| panic!("não instala"));
    assert_eq!(message(refused), NO_RETURN);
    assert!(service.ready().unwrap());

    std::fs::write(&manifest, text).unwrap();
    service
        .open_pending(|_| {
            assert_eq!(std::fs::read(&file).unwrap(), b"abcdef");
            Ok(())
        })
        .unwrap();
    let back = files::load(&service.root).back.unwrap();
    assert_eq!(back.commit, COMMIT);
    assert!(files::intact(&service.folder, &back));
    assert!(!service.ready().unwrap());
}

#[test]
fn a_develop_build_becomes_the_way_back() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, |_| panic!("sem rede"));
    let commit = format!("abc1234{}", "0".repeat(33));
    let saved = files::Saved {
        pending: Some(Pending {
            ready: true,
            commit: Some(commit.clone()),
            ..Pending::default()
        }),
        ..files::Saved::default()
    };
    files::save(&service.root, &saved).unwrap();
    std::fs::write(service.root.join(files::INSTALLER), "nova").unwrap();
    service
        .open_pending(|_| {
            let back = files::load(&service.root).back.unwrap();
            assert_eq!(back.commit, commit);
            assert!(files::intact(&service.folder, &back));
            Ok(())
        })
        .unwrap();
}

#[test]
fn failed_runs_and_old_requests_end() {
    for (conclusion, age, expected) in [
        ("failure", 0, BUILD_FAILED),
        ("success", 0, BROKEN),
        ("", BUILD_LIMIT, BUILD_FAILED),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let reply = finished(conclusion);
        let service = service(dir.path(), None, move |request| {
            if conclusion.is_empty() {
                Err(Failure::Network)
            } else {
                reply(request)
            }
        });
        // PR 35 no lugar de 36: a decifragem falha.
        pending(&service, 35, now() - age);
        run(service.follow(7, || panic!("não instala")));
        let build = service.state().unwrap().build.unwrap();
        assert!(matches!(build.phase, Phase::Failed));
        assert_eq!(build.error.as_deref(), Some(expected));
        assert!(!has_key(&service));
        assert!(files::load(&service.root).pending.is_none());
    }
}

#[test]
fn builds_and_checks_the_way_back() {
    assert!(files::same_commit("abc1234ffff", COMMIT));
    assert!(!files::same_commit("abc1234ffff", ""));
    let dir = tempfile::tempdir().unwrap();
    let mut service = service(dir.path(), None, |_| panic!("sem rede"));
    assert_eq!(message(service.open_return(|_| Ok(()))), RETURN_GONE);
    assert!(files::ensure_return(&service.root, &service.folder, COMMIT).unwrap());
    let file = service.folder.join(files::RETURN_FILE);
    assert_eq!(std::fs::read(&file).unwrap(), b"abcdef");
    service.open_return(|_| Ok(())).unwrap();
    std::fs::write(&file, "outra").unwrap();
    assert_eq!(message(service.open_return(|_| Ok(()))), RETURN_GONE);
    // Sem a build da pasta para a que roda, não há como voltar.
    service.commit = "fff0000";
    assert!(!files::ensure_return(&service.root, &service.folder, service.commit).unwrap());
}

#[test]
fn a_pr_needs_the_way_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut service = service(
        dir.path(),
        None,
        github(pull(36, OWNER_ID, "Collombaro", Some(1))),
    );
    service.commit = "";
    assert_eq!(message(run(service.request(36, Some(HEAD)))), NO_RETURN);
    assert!(!dispatched(&service) && !has_key(&service));
}

#[test]
fn cleans_only_closed_prs() {
    let dir = tempfile::tempdir().unwrap();
    let folders = dir.path().join("pr-teste/bancos");
    for name in ["36", "37", "38", "notas"] {
        std::fs::create_dir_all(folders.join(name)).unwrap();
    }
    let service = service(dir.path(), None, |request| {
        if request.url.ends_with("/pulls/37") {
            answer(200, json!({ "number": 37, "state": "closed" }))
        } else if request.url.ends_with("/pulls/38") {
            Err(Failure::Network)
        } else {
            answer(200, json!([pull(36, OWNER_ID, "Collombaro", Some(1))]))
        }
    });
    run(service.list()).unwrap();
    assert!(folders.join("36").exists());
    assert!(!folders.join("37").exists());
    assert!(folders.join("38").exists());
    assert!(folders.join("notas").exists());
}

#[test]
fn a_bad_state_file_does_not_stop_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), None, |_| panic!("sem rede"));
    for text in [None, Some(""), Some("{nada")] {
        std::fs::create_dir_all(&service.root).unwrap();
        if let Some(text) = text {
            std::fs::write(service.root.join("estado.json"), text).unwrap();
        }
        assert!(service.resume().is_none());
        assert!(service.state().unwrap().build.is_none());
    }
    // Ao abrir, a build da pasta que está rodando fica anotada.
    assert_eq!(service.folder_build().as_deref(), Some(COMMIT));
}
