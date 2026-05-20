// Copyright (c) Mysten Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use consensus_config::AuthorityIndex;
use parking_lot::RwLock;

use crate::{
    block::{BlockAPI, Slot, TestBlock, Transaction, VerifiedBlock},
    commit::LeaderStatus,
    context::Context,
    dag_state::DagState,
    leader_slot_decider::LeaderSlotDecider,
    storage::mem_store::MemStore,
    test_dag::{build_dag, build_dag_layer},
};

fn setup(num_authorities: usize) -> (Arc<Context>, Arc<RwLock<DagState>>, LeaderSlotDecider) {
    let (mut context, _) = Context::new_for_test(num_authorities);
    context.protocol_config.set_enable_v3_for_testing(true);
    let context = Arc::new(context);
    let dag_state = Arc::new(RwLock::new(DagState::new(
        context.clone(),
        Arc::new(MemStore::new()),
    )));
    let decider = LeaderSlotDecider::new(context.clone(), dag_state.clone());
    (context, dag_state, decider)
}

fn expect_commit(status: LeaderStatus, slot: Slot) -> VerifiedBlock {
    match status {
        LeaderStatus::Commit(block) => {
            assert_eq!(block.author(), slot.authority);
            assert_eq!(block.round(), slot.round);
            block
        }
        other => panic!("Expected Commit, got {other:?}"),
    }
}

fn expect_skip(status: LeaderStatus, slot: Slot) {
    match status {
        LeaderStatus::Skip(s) => assert_eq!(s, slot),
        other => panic!("Expected Skip, got {other:?}"),
    }
}

fn expect_undecided(status: LeaderStatus, slot: Slot) {
    match status {
        LeaderStatus::Undecided(s) => assert_eq!(s, slot),
        other => panic!("Expected Undecided, got {other:?}"),
    }
}

/// A fully connected round 2 commits the round-1 leader directly.
#[tokio::test]
async fn try_direct_decide_commit() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    build_dag(context, dag_state, None, 2);

    let slot = Slot::new_for_test(1, 0);
    let status = decider.try_direct_decide(slot);

    expect_commit(status, slot);
}

/// When every round-2 block omits the round-1 leader, it is directly skipped.
#[tokio::test]
async fn try_direct_decide_skip() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let refs_without_leader: Vec<_> = refs_round_1
        .into_iter()
        .filter(|r| r.author != AuthorityIndex::new_for_test(0))
        .collect();
    build_dag(context, dag_state, Some(refs_without_leader), 2);

    let slot = Slot::new_for_test(1, 0);
    let status = decider.try_direct_decide(slot);

    expect_skip(status, slot);
}

/// Without next-round quorum, no decision is possible — Undecided.
#[tokio::test]
async fn try_direct_decide_undecided_no_next_round_quorum() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);

    let slot = Slot::new_for_test(1, 0);
    expect_undecided(decider.try_direct_decide(slot), slot);

    let connections = context
        .committee
        .authorities()
        .take((context.committee.quorum_threshold() - 1) as usize)
        .map(|authority| (authority.0, refs_round_1.clone()))
        .collect();
    build_dag_layer(connections, dag_state);

    expect_undecided(decider.try_direct_decide(slot), slot);
}

/// Round 2 has neither quorum-many votes for nor quorum-many blames against
/// the leader — direct decision must be Undecided.
#[tokio::test]
async fn try_direct_decide_undecided_split() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let refs_without_leader: Vec<_> = refs_round_1
        .iter()
        .cloned()
        .filter(|r| r.author != AuthorityIndex::new_for_test(0))
        .collect();

    // 2 round-2 blocks reference all of round 1 (votes for leader); 2 omit
    // the leader. Total votes for leader = 2, against = 2 — neither side has
    // quorum (3) of stake.
    let mut authorities = context.committee.authorities();
    let mut connections = vec![];
    for _ in 0..2 {
        connections.push((authorities.next().unwrap().0, refs_round_1.clone()));
    }
    for _ in 0..2 {
        connections.push((authorities.next().unwrap().0, refs_without_leader.clone()));
    }
    build_dag_layer(connections, dag_state.clone());

    let slot = Slot::new_for_test(1, 0);
    let status = decider.try_direct_decide(slot);

    expect_undecided(status, slot);
}

/// Equivocation in the leader slot does not prevent directly committing the
/// one block with quorum children.
#[tokio::test]
async fn try_direct_decide_equivocating_commit() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let slot = Slot::new_for_test(1, 1);
    let leader_ref = refs_round_1
        .iter()
        .find(|r| r.author == slot.authority)
        .copied()
        .expect("leader block should exist");
    let leader = dag_state
        .read()
        .get_block(&leader_ref)
        .expect("leader block should be in dag");
    let equivocating_leader = VerifiedBlock::new_for_test(
        TestBlock::new(slot.round, slot.authority.value() as u32)
            .set_ancestors(leader.ancestors().to_vec())
            .set_transactions(vec![Transaction::new(vec![1])])
            .build(),
    );
    let equivocating_leader_ref = equivocating_leader.reference();
    dag_state.write().accept_block(equivocating_leader);

    let refs_without_leader: Vec<_> = refs_round_1
        .iter()
        .cloned()
        .filter(|r| *r != leader_ref)
        .chain(std::iter::once(equivocating_leader_ref))
        .collect();
    let mut authorities = context.committee.authorities();
    let connections = vec![
        (authorities.next().unwrap().0, refs_round_1.clone()),
        (authorities.next().unwrap().0, refs_round_1.clone()),
        (authorities.next().unwrap().0, refs_round_1.clone()),
        (authorities.next().unwrap().0, refs_without_leader),
    ];
    build_dag_layer(connections, dag_state.clone());

    let committed = expect_commit(decider.try_direct_decide(slot), slot);
    assert_eq!(committed.reference(), leader_ref);
}

/// Equivocation in the leader slot is directly skipped only when every block in
/// the slot has quorum blame.
#[tokio::test]
async fn try_direct_decide_equivocating_skip() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let slot = Slot::new_for_test(1, 1);
    let leader = dag_state
        .read()
        .get_block(
            refs_round_1
                .iter()
                .find(|r| r.author == slot.authority)
                .expect("leader block should exist"),
        )
        .expect("leader block should be in dag");
    let equivocating_leader = VerifiedBlock::new_for_test(
        TestBlock::new(slot.round, slot.authority.value() as u32)
            .set_ancestors(leader.ancestors().to_vec())
            .set_transactions(vec![Transaction::new(vec![1])])
            .build(),
    );
    dag_state.write().accept_block(equivocating_leader);

    let refs_without_slot: Vec<_> = refs_round_1
        .into_iter()
        .filter(|r| r.author != slot.authority)
        .collect();
    let connections = context
        .committee
        .authorities()
        .map(|authority| (authority.0, refs_without_slot.clone()))
        .collect();
    build_dag_layer(connections, dag_state.clone());

    expect_skip(decider.try_direct_decide(slot), slot);
}

/// An anchor whose causal history includes the round-1 leader certifies it
/// indirectly — we must commit.
#[tokio::test]
async fn try_indirect_decide_commit() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    // Fully connected DAG up to round 4. Round 2 has all 4 round-1 blocks as
    // ancestors, so the round-1 leader is certified. Anchor is any round-4
    // block.
    let refs_round_4 = build_dag(context.clone(), dag_state.clone(), None, 4);
    let anchor = dag_state.read().get_block(&refs_round_4[0]).unwrap();

    let slot = Slot::new_for_test(1, 0);
    let statuses = decider.try_indirect_decide(&anchor, &[slot]);

    assert_eq!(statuses.len(), 1);
    expect_commit(statuses.into_iter().next().unwrap(), slot);
}

/// No round-2 block references the round-1 leader, so the anchor's causal
/// history does not certify it — Skip.
#[tokio::test]
async fn try_indirect_decide_skip() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let refs_without_leader: Vec<_> = refs_round_1
        .into_iter()
        .filter(|r| r.author != AuthorityIndex::new_for_test(0))
        .collect();
    let refs_round_2 = build_dag(
        context.clone(),
        dag_state.clone(),
        Some(refs_without_leader),
        2,
    );
    let refs_round_3 = build_dag(context.clone(), dag_state.clone(), Some(refs_round_2), 3);

    let anchor = dag_state.read().get_block(&refs_round_3[0]).unwrap();

    let slot = Slot::new_for_test(1, 0);
    let statuses = decider.try_indirect_decide(&anchor, &[slot]);

    assert_eq!(statuses.len(), 1);
    expect_skip(statuses.into_iter().next().unwrap(), slot);
}

/// One call covers multiple slots at the same decision round; each slot is
/// decided independently against the same BFS-collected vote map.
#[tokio::test]
async fn try_indirect_decide_multi_slot() {
    telemetry_subscribers::init_for_testing();
    let (context, dag_state, decider) = setup(4);

    // Round 1 fully. Round 2 omits authority-0's round-1 block but includes
    // authorities 1..3. Round 3 fully on top.
    let refs_round_1 = build_dag(context.clone(), dag_state.clone(), None, 1);
    let refs_without_leader_0: Vec<_> = refs_round_1
        .iter()
        .cloned()
        .filter(|r| r.author != AuthorityIndex::new_for_test(0))
        .collect();
    let refs_round_2 = build_dag(
        context.clone(),
        dag_state.clone(),
        Some(refs_without_leader_0),
        2,
    );
    let refs_round_3 = build_dag(context.clone(), dag_state.clone(), Some(refs_round_2), 3);

    let anchor = dag_state.read().get_block(&refs_round_3[0]).unwrap();

    let slots = vec![Slot::new_for_test(1, 0), Slot::new_for_test(1, 1)];
    let statuses = decider.try_indirect_decide(&anchor, &slots);

    assert_eq!(statuses.len(), 2);
    let mut iter = statuses.into_iter();
    // (1, 0) — never referenced → Skip.
    expect_skip(iter.next().unwrap(), slots[0]);
    // (1, 1) — referenced by all 4 round-2 blocks → Commit.
    expect_commit(iter.next().unwrap(), slots[1]);
}
