use std::fs;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use windmill_runner::domain::roadmap::NodeState;
use windmill_runner::domain::step::SessionState;
use windmill_runner::roadmaps::RoadmapsError;

use crate::world::World;

#[tokio::test]
async fn a_node_is_taken_worked_and_let_go_once_its_session_has_stopped_writing() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;

    runner.do_round().await.unwrap();
    runner.do_round().await.unwrap();
    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --session-id"]
    );
    assert_eq!(world.worktree_names(), ["big-task"]);

    world.scene.borrow_mut().set_node("big-task", NodeState::Complete);
    runner.do_round().await.unwrap();
    assert_eq!(world.scene.borrow_mut().take_events(), [""; 0]);

    world.scene.borrow_mut().set_session("big-task", SessionState::Idle);
    runner.do_round().await.unwrap();
    runner.do_round().await.unwrap();
    assert_eq!(world.scene.borrow_mut().take_events(), ["close big-task"]);
    assert_eq!(world.worktree_names(), [""; 0]);
}

#[tokio::test]
async fn a_restarted_runner_goes_on_with_the_session_it_finds() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut first_runner = world.start_runner().await;
    first_runner.do_round().await.unwrap();
    drop(first_runner);

    let mut second_runner = world.start_runner().await;
    second_runner.do_round().await.unwrap();
    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --session-id"]
    );
    drop(second_runner);

    world.scene.borrow_mut().sessions.clear();
    let mut runner_after_a_reboot = world.start_runner().await;
    runner_after_a_reboot.do_round().await.unwrap();
    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --resume"]
    );
}

#[tokio::test]
async fn a_question_leaves_the_runner_free_and_its_answer_goes_to_the_same_session() {
    let world = World::new(&[
        ("big-task", NodeState::Available),
        ("small-task", NodeState::Available),
    ]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();

    world.scene.borrow_mut().set_node("big-task", NodeState::Locked);
    world.scene.borrow_mut().set_session("big-task", SessionState::Idle);
    runner.do_round().await.unwrap();

    world.scene.borrow_mut().set_node("big-task", NodeState::Available);
    runner.do_round().await.unwrap();
    world.scene.borrow_mut().set_node("small-task", NodeState::Complete);
    world.scene.borrow_mut().set_session("small-task", SessionState::Idle);
    runner.do_round().await.unwrap();
    runner.do_round().await.unwrap();

    assert_eq!(
        world.scene.borrow_mut().take_events(),
        [
            "open big-task --session-id",
            "open small-task --session-id",
            "close small-task",
            "type Your node `big-task` in the roadmap `t_0000000000000001` can be worked again.",
        ]
    );
}

#[tokio::test]
async fn a_session_that_completes_its_node_while_it_is_looked_at_is_not_reminded() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();

    world.scene.borrow_mut().set_session("big-task", SessionState::Idle);
    world.scene.borrow_mut().completes_when_looked_at = Some("big-task");
    runner.do_round().await.unwrap();

    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --session-id", "close big-task"]
    );
}

#[tokio::test]
async fn a_new_session_takes_over_in_the_same_worktree_when_the_conversation_is_lost() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();

    let lost_session = *world.scene.borrow().sessions.keys().next().unwrap();
    let screen = format!(
        "No conversation found with session ID: {}",
        lost_session.as_uuid()
    );
    world.scene.borrow_mut().set_session("big-task", SessionState::NotStarted { screen });
    runner.do_round().await.unwrap();
    runner.do_round().await.unwrap();

    assert_eq!(
        world.scene.borrow_mut().take_events(),
        [
            "open big-task --session-id",
            "close big-task",
            "open big-task --session-id",
        ]
    );
    assert!(!world.scene.borrow().sessions.contains_key(&lost_session));
    assert_eq!(world.worktree_names(), ["big-task"]);
}

#[tokio::test]
async fn a_failure_stops_the_runner_until_one_look_has_gone_well() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let busy = || RoadmapsError::Refused {
        tool: "roadmap_get_tree",
        reason: "it answered 503 Service Unavailable".to_owned(),
    };
    let every = Duration::from_millis(1);
    let never = CancellationToken::new();

    world.scene.borrow_mut().failures.push_back(busy());
    let mut runner = world.start_runner().await;
    let stopped = runner.run(every, &never).await.unwrap_err();
    assert_eq!(
        stopped.to_string(),
        "Windmill refused roadmap_get_tree: it answered 503 Service Unavailable"
    );

    runner.do_round().await.unwrap();
    world.scene.borrow_mut().failures.extend([busy(), RoadmapsError::KeyRefused]);
    let stopped = runner.run(every, &never).await.unwrap_err();
    assert_eq!(stopped.to_string(), RoadmapsError::KeyRefused.to_string());
}

#[tokio::test]
async fn a_session_that_stops_early_is_reminded_once_and_then_left_to_the_owner() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();

    let mut news = Vec::new();
    for _ in 0..3 {
        world.scene.borrow_mut().set_session("big-task", SessionState::Idle);
        news.push(runner.do_round().await.unwrap().unwrap());
    }

    let called =
        "big-task: its session stopped twice and the node is still available. Type to it to go on";
    let reminded = "big-task: its session stopped early and is reminded";
    assert_eq!(news, [reminded, called, called]);
    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --session-id", "type You stopped,"]
    );
}

#[tokio::test]
async fn a_node_whose_terminal_did_not_open_is_still_held_after_a_restart() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut first_runner = world.start_runner().await;
    world.scene.borrow_mut().opens_fail = true;
    first_runner.do_round().await.unwrap_err();
    drop(first_runner);

    world.scene.borrow_mut().opens_fail = false;
    let mut second_runner = world.start_runner().await;
    second_runner.do_round().await.unwrap();

    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --resume"]
    );
}

#[tokio::test]
async fn a_finished_node_with_uncommitted_work_is_let_go_once_and_its_worktree_stays() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();
    fs::write(
        world.worktrees().join("big-task/notes.txt"),
        "Uncommitted notes",
    )
    .unwrap();

    world.scene.borrow_mut().set_node("big-task", NodeState::Complete);
    world.scene.borrow_mut().set_session("big-task", SessionState::Idle);
    let let_go = runner.do_round().await.unwrap().unwrap();
    let after = runner.do_round().await.unwrap();

    assert!(let_go.contains("Its worktree stays at"));
    assert_eq!(after, None);
    assert_eq!(world.worktree_names(), ["big-task"]);
}

#[tokio::test]
async fn no_node_is_let_go_while_the_legend_lacks_the_agents_kind() {
    let world = World::new(&[("big-task", NodeState::Available)]);
    let mut runner = world.start_runner().await;
    runner.do_round().await.unwrap();
    world.scene.borrow_mut().set_session("big-task", SessionState::Idle);

    world.scene.borrow_mut().kind_is_gone = true;
    let refused = runner.do_round().await.unwrap_err();

    assert_eq!(
        refused.to_string(),
        "the roadmap's legend has no kind with the agent's label"
    );
    assert_eq!(
        world.scene.borrow_mut().take_events(),
        ["open big-task --session-id"]
    );
}
