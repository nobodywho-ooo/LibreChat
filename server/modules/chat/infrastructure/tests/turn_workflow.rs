#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use chat_domain::MessageId;
use chat_infrastructure::{Chat, TurnInput, TurnWorkflows};
use serde_json::{Value, json};
use shared_application::Db;
use shared_domain::{Actor, ConversationId};
use temporalio_sdk::testing::{LocalWorkflowEnvironmentOptions, WorkflowEnvironment};

use common::fake_vllm::{FakeVllm, TEXT_REPLY, TITLE};
use common::{FakeModel, build_first_message, build_turn_service, create_user, start};

async fn find_reply_content(db: &Db, reply: MessageId) -> Option<Value> {
    let mut tx = db.read(Actor::System).await.unwrap();
    let content: Option<Value> = sqlx::query_scalar("SELECT content FROM messages WHERE id = $1")
        .bind(reply.0)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
    tx.commit(content).await.unwrap().into_inner()
}

async fn find_title(db: &Db, conversation: ConversationId) -> Option<String> {
    let mut tx = db.read(Actor::System).await.unwrap();
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM conversations WHERE id = $1")
        .bind(conversation.0)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit(title).await.unwrap().into_inner()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_turn_run_by_temporal_stores_its_reply_and_title(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turn = start(
        &db,
        &build_turn_service(FakeModel::replying(Vec::new())),
        alice,
        build_first_message("Hi"),
    )
    .await;
    let (reply, conversation) = (turn.reply_id, turn.conversation_id);
    let env = WorkflowEnvironment::start_local(LocalWorkflowEnvironmentOptions::default())
        .await
        .unwrap();
    let vllm = FakeVllm::start(None, TEXT_REPLY).await;
    let chat = Chat::new(db.clone(), vllm.connect(None), None, None, None, None)
        .attach_turn_workflows(TurnWorkflows::from_client(env.client().clone()));
    let mut worker = chat.build_turn_worker().unwrap().unwrap();

    TurnWorkflows::from_client(env.client().clone())
        .start(TurnInput { actor: alice, turn })
        .await
        .unwrap();
    let stored = async {
        loop {
            if let Some(content) = find_reply_content(&db, reply).await {
                return content;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let content = tokio::select! {
        content = tokio::time::timeout(Duration::from_secs(60), stored) => content.unwrap(),
        ran = worker.run() => panic!("the worker stopped: {ran:?}"),
    };

    assert_eq!(
        content,
        json!([
            { "type": "think", "think": "Thinking done." },
            { "type": "text", "text": "Ahoj, světe!" },
        ])
    );
    assert_eq!(find_title(&db, conversation).await.as_deref(), Some(TITLE));
    drop(worker);
    env.shutdown().await.unwrap();
}
