// Copyright (c) Mysten Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{
    fmt::{Display, Formatter},
    ops::{Index, IndexMut},
};

use mysten_network::Multiaddr;
use serde::{Deserialize, Serialize};

use crate::{AuthorityName, NetworkPublicKey, ProtocolPublicKey};

/// Committee of the consensus protocol is updated each epoch.
pub type Epoch = u64;

/// Voting power of an authority, roughly proportional to the actual amount of Sui staked
/// by the authority.
/// Total stake / voting power of all authorities should sum to 10,000.
pub type Stake = u64;

/// Committee is the set of authorities that participate in the consensus protocol for this epoch.
/// Its configuration is stored and computed on chain.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Committee {
    /// The epoch number of this committee
    epoch: Epoch,
    /// Protocol and network info of each authority.
    authorities: Vec<Authority>,
    /// Total stake in the committee.
    total_stake: Stake,
    /// Various thresholds in the DAG.
    quorum_threshold: Stake,
    certification_threshold: Stake,
    validity_threshold: Stake,
}

impl Committee {
    pub fn new(epoch: Epoch, authorities: Vec<Authority>) -> Self {
        assert!(!authorities.is_empty(), "Committee cannot be empty!");
        assert!(
            authorities.len() < u32::MAX as usize,
            "Too many authorities ({})!",
            authorities.len()
        );

        let total_stake: Stake = authorities.iter().map(|a| a.stake).sum();
        assert_ne!(total_stake, 0, "Total stake cannot be zero!");

        // Tolerate integer f faults when total stake is 3f+1.
        let fault_tolerance = (total_stake - 1) / 3;
        let quorum_threshold = total_stake - fault_tolerance;
        let validity_threshold = fault_tolerance + 1;
        assert!(
            2 * quorum_threshold - fault_tolerance > total_stake,
            "Quorum must intersect under maxim equivocations! Quorum: {quorum_threshold}, Fault tolerance: {fault_tolerance}, Total: {total_stake}"
        );

        Self {
            epoch,
            authorities,
            total_stake,
            quorum_threshold,
            validity_threshold,

            // Pre-v3 values, which are unused.
            certification_threshold: quorum_threshold,
        }
    }

    /// Constructs a committee with thresholds derived from hybrid fault budget
    /// (`malicious_stake = f`, `crash_stake = c`).
    ///
    /// Nominally, the total stake is `nominal_total_stake = 5f + 3c + 1`;
    /// and the thresholds evaluate to:
    ///
    /// - `validity_threshold                 = f + c + 1`
    /// - `certification_threshold  = 2f + c + 1`
    /// - `quorum_threshold                   = 4f + 2c + 1`
    ///
    /// But the actual total stakes specified by the authorities may differ
    /// from the nominal total stake computed above. We will scale `f` and `c`
    /// from the nominal value to actual value via via ceiling division
    /// (`ceil({f, c} * (actual_total_stake - 1) / (nominal_total_stake - 1))`).
    /// Then the thresholds are computed with scaled `f` and `c`.
    /// Ceiling rounding guarantees the two stake-safety invariants hold
    /// with the actual stake:
    ///
    /// - `certification  + quorum >= total_stake + f + 1`
    pub fn new_v3(
        epoch: Epoch,
        authorities: Vec<Authority>,
        malicious_stake: Stake,
        crash_stake: Stake,
    ) -> Self {
        assert!(!authorities.is_empty(), "Committee cannot be empty!");
        assert!(
            authorities.len() < u32::MAX as usize,
            "Too many authorities ({})!",
            authorities.len()
        );

        let actual_total_stake: Stake = authorities.iter().map(|a| a.stake).sum();
        assert_ne!(actual_total_stake, 0, "Total stake cannot be zero!");

        // Scale malicious and crash stakes to the real committee stake. The
        // denominator `5f + 3c` equals `nominal_total_stake - 1`; when both
        // fault budgets are zero there's nothing to scale and the committee
        // reduces to a single trusted authority.
        let base_stake = 5 * malicious_stake + 3 * crash_stake;
        let (f, c) = if base_stake > 0 {
            let scale = |nominal: Stake| -> Stake {
                nominal
                    .checked_mul(actual_total_stake - 1)
                    .expect("stake product overflowed in new_v3 scaling")
                    .div_ceil(base_stake)
            };
            (scale(malicious_stake), scale(crash_stake))
        } else {
            assert_eq!(
                authorities.len(),
                1,
                "With zero fault budget, there must be exactly 1 authority"
            );
            (0, 0)
        };

        // Compute v3 thresholds.
        let validity_threshold = f + c + 1;
        let certification_threshold = 2 * f + c + 1;
        let quorum_threshold = 4 * f + 2 * c + 1;

        // Stake-safety invariants as a safety net. Skipped for the degenerate
        // single-authority case (base_stake == 0), where the sole authority is
        // trusted and any threshold >= 1 is trivially reachable.
        if base_stake > 0 {
            // (A) certification + quorum >= actual_total_stake + f + 1
            assert!(
                certification_threshold + quorum_threshold >= actual_total_stake + f + 1,
                "Stake-safety invariant (A) violated: \
                 committed_cert ({certification_threshold}) + \
                 quorum ({quorum_threshold}) - actual_total_stake \
                 ({actual_total_stake}) < f + 1 ({})",
                f + 1
            );
        }

        Self {
            epoch,
            total_stake: actual_total_stake,
            quorum_threshold,
            certification_threshold,
            validity_threshold,
            authorities,
        }
    }

    // -----------------------------------------------------------------------
    // Accessors to Committee fields.

    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub fn total_stake(&self) -> Stake {
        self.total_stake
    }

    pub fn quorum_threshold(&self) -> Stake {
        self.quorum_threshold
    }

    pub fn certification_threshold(&self) -> Stake {
        self.certification_threshold
    }

    pub fn validity_threshold(&self) -> Stake {
        self.validity_threshold
    }

    pub fn stake(&self, authority_index: AuthorityIndex) -> Stake {
        self.authorities[authority_index].stake
    }

    pub fn authority(&self, authority_index: AuthorityIndex) -> &Authority {
        &self.authorities[authority_index]
    }

    pub fn authorities(&self) -> impl Iterator<Item = (AuthorityIndex, &Authority)> {
        self.authorities
            .iter()
            .enumerate()
            .map(|(i, a)| (AuthorityIndex(i as u32), a))
    }

    /// Returns the authorities as a slice, preserving their order (and hence
    /// their `AuthorityIndex` values). Useful for rebuilding a `Committee` with
    /// different threshold parameters while keeping the same authority set.
    pub fn authorities_slice(&self) -> &[Authority] {
        &self.authorities
    }

    // -----------------------------------------------------------------------
    // Helpers for Committee properties.

    /// Returns true if the provided stake has reached quorum (2f+1).
    pub fn reached_quorum(&self, stake: Stake) -> bool {
        stake >= self.quorum_threshold()
    }

    /// Returns true if the provided stake has reached validity (f+1).
    pub fn reached_validity(&self, stake: Stake) -> bool {
        stake >= self.validity_threshold()
    }

    /// Converts an index to an AuthorityIndex, if valid.
    /// Returns None if index is out of bound.
    pub fn to_authority_index(&self, index: usize) -> Option<AuthorityIndex> {
        if index < self.authorities.len() {
            Some(AuthorityIndex(index as u32))
        } else {
            None
        }
    }

    /// Returns true if the provided index is valid.
    pub fn is_valid_index(&self, index: AuthorityIndex) -> bool {
        index.value() < self.size()
    }

    /// Returns number of authorities in the committee.
    pub fn size(&self) -> usize {
        self.authorities.len()
    }
}

/// Represents one authority in the committee.
///
/// NOTE: this is intentionally un-cloneable, to encourage only copying relevant fields.
/// AuthorityIndex should be used to reference an authority instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Authority {
    /// Voting power of the authority in the committee.
    pub stake: Stake,
    /// Network address for communicating with the authority.
    pub address: Multiaddr,
    /// The authority's hostname, for metrics and logging.
    pub hostname: String,
    /// The authority's name, matching AuthorityName on the Sui side.
    pub authority_name: AuthorityName,
    /// The authority's public key for verifying blocks.
    pub protocol_key: ProtocolPublicKey,
    /// The authority's public key for TLS and as network identity.
    pub network_key: NetworkPublicKey,
}

/// Each authority is uniquely identified by its AuthorityIndex in the Committee.
/// AuthorityIndex is between 0 (inclusive) and the total number of authorities (exclusive).
///
/// NOTE: for safety, invalid AuthorityIndex should be impossible to create. So AuthorityIndex
/// should not be created or incremented outside of this file. AuthorityIndex received from peers
/// should be validated before use.
#[derive(
    Eq, PartialEq, Ord, PartialOrd, Clone, Copy, Debug, Default, Hash, Serialize, Deserialize,
)]
pub struct AuthorityIndex(u32);

impl AuthorityIndex {
    // Minimum committee size is 1, so 0 index is always valid.
    pub const ZERO: Self = Self(0);

    // Only for scanning rows in the database. Invalid elsewhere.
    pub const MIN: Self = Self::ZERO;
    pub const MAX: Self = Self(u32::MAX);

    pub fn value(&self) -> usize {
        self.0 as usize
    }
}

impl AuthorityIndex {
    pub fn new_for_test(index: u32) -> Self {
        Self(index)
    }
}

impl Display for AuthorityIndex {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}]", self.value())
    }
}

impl<T, const N: usize> Index<AuthorityIndex> for [T; N] {
    type Output = T;

    fn index(&self, index: AuthorityIndex) -> &Self::Output {
        self.get(index.value()).unwrap()
    }
}

impl<T> Index<AuthorityIndex> for Vec<T> {
    type Output = T;

    fn index(&self, index: AuthorityIndex) -> &Self::Output {
        self.get(index.value()).unwrap()
    }
}

impl<T, const N: usize> IndexMut<AuthorityIndex> for [T; N] {
    fn index_mut(&mut self, index: AuthorityIndex) -> &mut Self::Output {
        self.get_mut(index.value()).unwrap()
    }
}

impl<T> IndexMut<AuthorityIndex> for Vec<T> {
    fn index_mut(&mut self, index: AuthorityIndex) -> &mut Self::Output {
        self.get_mut(index.value()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{local_committee_and_keys, local_committee_and_keys_with_test_options};

    #[test]
    fn committee_basic() {
        // GIVEN
        let epoch = 100;
        let num_of_authorities = 10;
        let authority_stakes = (1..=num_of_authorities).map(|s| s as Stake).collect();
        let (committee, _) = local_committee_and_keys(epoch, authority_stakes);

        // THEN make sure the output Committee fields are populated correctly.
        assert_eq!(committee.size(), num_of_authorities);
        for (i, authority) in committee.authorities() {
            assert_eq!((i.value() + 1) as Stake, authority.stake);
        }

        // AND ensure thresholds are calculated correctly.
        assert_eq!(committee.total_stake(), 55);
        assert_eq!(committee.quorum_threshold(), 37);
        assert_eq!(committee.validity_threshold(), 19);
    }

    #[test]
    fn committee_different_sizes() {
        let epoch = 100;

        {
            let num_of_authorities = 11;
            let authority_stakes = (1..=num_of_authorities).map(|_| 1 as Stake).collect();
            let (committee, _) = local_committee_and_keys(epoch, authority_stakes);

            // AND ensure thresholds are calculated correctly.
            assert_eq!(committee.total_stake(), 11);
            assert_eq!(committee.quorum_threshold(), 8);
            assert_eq!(committee.validity_threshold(), 4);
        }

        {
            let num_of_authorities = 12;
            let authority_stakes = (1..=num_of_authorities).map(|_| 10 as Stake).collect();
            let (committee, _) = local_committee_and_keys(epoch, authority_stakes);

            // AND ensure thresholds are calculated correctly.
            assert_eq!(committee.total_stake(), 120);
            assert_eq!(committee.quorum_threshold(), 81);
            assert_eq!(committee.validity_threshold(), 40);
        }
    }

    #[test]
    fn committee_classic_path_certification_aliases_quorum() {
        let epoch = 100;
        let authority_stakes = vec![1 as Stake; 4];
        let (committee, _) =
            local_committee_and_keys_with_test_options(epoch, authority_stakes, false);
        // Classic BFT path preserves the prior alias: certification getter
        // returns quorum_threshold.
        assert_eq!(
            committee.certification_threshold(),
            committee.quorum_threshold()
        );
    }

    fn seed_committee_with_total_stake(total_stake: Stake) -> Committee {
        // Spreads `total_stake` across 4 authorities (sandbox-safe addresses).
        let per = total_stake / 4;
        let remainder = total_stake - per * 3;
        let stakes = vec![per, per, per, remainder];
        let (committee, _) = local_committee_and_keys_with_test_options(0, stakes, false);
        assert_eq!(committee.total_stake(), total_stake);
        committee
    }

    #[test]
    fn committee_v3_thresholds_nominal() {
        // Actual stake equals the nominal budget (5f + 3c + 1 with f=c=1250):
        // thresholds match the nominal formulas.
        let seed = seed_committee_with_total_stake(10_001);
        let committee = Committee::new_v3(
            seed.epoch(),
            seed.authorities_slice().to_vec(),
            1_250,
            1_250,
        );
        assert_eq!(committee.validity_threshold(), 2_501);
        assert_eq!(committee.certification_threshold(), 3_751);
        assert_eq!(committee.quorum_threshold(), 7_501);
        assert_eq!(committee.total_stake(), 10_001);
    }

    #[test]
    fn committee_v3_thresholds_scaled_up() {
        // Actual stake is double the nominal budget. Note the scale factor is
        // (actual - 1) / (5f + 3c), not actual / (5f + 3c); for T=20002 it gives
        // f_scaled = ceil(1250 * 20001 / 10000) = 2501, one above twice the
        // nominal 1250. Thresholds follow from f_scaled = c_scaled = 2501.
        let seed = seed_committee_with_total_stake(20_002);
        let committee = Committee::new_v3(
            seed.epoch(),
            seed.authorities_slice().to_vec(),
            1_250,
            1_250,
        );
        assert_eq!(committee.validity_threshold(), 5_003); // 2501 + 2501 + 1
        assert_eq!(committee.certification_threshold(), 7_504); // 2*2501 + 2501 + 1
        assert_eq!(committee.quorum_threshold(), 15_007); // 4*2501 + 2*2501 + 1
    }

    #[test]
    fn committee_v3_thresholds_scaled_with_remainder() {
        // Non-integer scale factor: f and c are each ceil(nominal * (T-1) / (5f+3c)),
        // then the four thresholds are composed from the scaled values.
        let actual: Stake = 15_000;
        let seed = seed_committee_with_total_stake(actual);
        let committee = Committee::new_v3(
            seed.epoch(),
            seed.authorities_slice().to_vec(),
            1_250,
            1_250,
        );
        let base_stake: Stake = 5 * 1_250 + 3 * 1_250;
        let ceil_div = |n: Stake, d: Stake| n.div_ceil(d);
        let f_scaled = ceil_div(1_250 * (actual - 1), base_stake);
        let c_scaled = ceil_div(1_250 * (actual - 1), base_stake);
        assert_eq!(committee.validity_threshold(), f_scaled + c_scaled + 1);
        assert_eq!(
            committee.certification_threshold(),
            2 * f_scaled + c_scaled + 1
        );
        assert_eq!(
            committee.quorum_threshold(),
            4 * f_scaled + 2 * c_scaled + 1
        );
    }

    #[test]
    fn committee_v3_invariants_hold_at_tight_boundary() {
        // At actual_total_stake = nominal_total_stake + 1, ceiling rounding is
        // load-bearing. Invariant (A) should still hold; note the RHS uses the
        // nominal f, which is a looser (safer) bound than the scaled value
        // asserted inside `new_v3`.
        let seed = seed_committee_with_total_stake(10_002);
        let committee = Committee::new_v3(
            seed.epoch(),
            seed.authorities_slice().to_vec(),
            1_250,
            1_250,
        );
        let t = committee.total_stake();
        // (A) committed_cert + quorum >= T + f + 1
        assert!(
            committee.certification_threshold() + committee.quorum_threshold()
                >= t + 1_250 + 1
        );
    }

    #[test]
    fn committee_v3_no_fault_budget_single_authority() {
        // f=c=0: single trusted authority, all thresholds collapse to 1.
        let (seed, _) = local_committee_and_keys_with_test_options(0, vec![100 as Stake], false);
        let committee = Committee::new_v3(seed.epoch(), seed.authorities_slice().to_vec(), 0, 0);
        assert_eq!(committee.validity_threshold(), 1);
        assert_eq!(committee.certification_threshold(), 1);
        assert_eq!(committee.quorum_threshold(), 1);
    }

    #[test]
    #[should_panic(expected = "With zero fault budget")]
    fn committee_v3_no_fault_budget_multi_authority_panics() {
        // f=c=0 but more than one authority: inconsistent config.
        let (seed, _) = local_committee_and_keys_with_test_options(0, vec![1 as Stake; 4], false);
        Committee::new_v3(seed.epoch(), seed.authorities_slice().to_vec(), 0, 0);
    }

    #[test]
    #[should_panic(expected = "Total stake cannot be zero!")]
    fn committee_v3_zero_actual_stake_panics() {
        let zero_stake_authorities: Vec<Authority> = {
            let (seed, _) =
                local_committee_and_keys_with_test_options(0, vec![1 as Stake; 4], false);
            seed.authorities_slice()
                .iter()
                .map(|a| Authority {
                    stake: 0,
                    ..a.clone()
                })
                .collect()
        };
        Committee::new_v3(0, zero_stake_authorities, 1_250, 1_250);
    }
}
