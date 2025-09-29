#[cfg(test)]
mod test_tp_downscale {
    use crate::{TronLightClientState, SR, MaxExpectedValidators, MaxExpectedVoters, MaxWitnessPermissionKeys};
    use crate::protocol::Block;
    use sp_runtime::{BoundedBTreeMap, BoundedVec};

    #[test]
    fn test_tp_decrease_scaling_units() {
        // Test that TP decrease properly converts SUN to TRX before scaling votes
        let mut client = TronLightClientState::new(
            BoundedVec::new(),
            BoundedVec::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            [0u8; 21],
            0,
            Block::default(),
        ).unwrap();

        // Set up a voter with 1000 TRX (1,000,000 SUN) TP
        let voter = [1u8; 21];
        let initial_tp = 1_000_000; // 1000 TRX in SUN
        client.voter_tp.try_insert(voter, initial_tp).unwrap();

        // Give voter votes for 2 candidates: 300 TRX and 200 TRX
        let mut voter_votes = BoundedBTreeMap::new();
        voter_votes.try_insert([2u8; 21], 300).unwrap(); // 300 TRX votes
        voter_votes.try_insert([3u8; 21], 200).unwrap(); // 200 TRX votes
        client.voter_votes.try_insert(voter, voter_votes).unwrap();

        // Decrease TP by 500 TRX (500,000 SUN) - should scale down votes proportionally
        let tp_decrease = -500_000; // -500 TRX in SUN
        client.adjust_tron_power(voter, tp_decrease).unwrap();

        // Check final TP
        assert_eq!(client.voter_tp.get(&voter), Some(&500_000)); // 500 TRX remaining

        // Check that votes were scaled down proportionally
        let final_votes = client.voter_votes.get(&voter).unwrap();
        let candidate1_votes = final_votes.get(&[2u8; 21]).unwrap();
        let candidate2_votes = final_votes.get(&[3u8; 21]).unwrap();

        // Original: 300 + 200 = 500 TRX total
        // New TP: 500 TRX (50% of original)
        // Expected: 300 * 500/500 = 300, 200 * 500/500 = 200 (no change since TP = total votes)
        // But if we had more votes than TP, it would scale down
        assert_eq!(*candidate1_votes, 300);
        assert_eq!(*candidate2_votes, 200);
    }

    #[test]
    fn test_tp_decrease_scaling_with_overflow() {
        // Test scaling when votes exceed available TP
        let mut client = TronLightClientState::new(
            BoundedVec::new(),
            BoundedVec::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            BoundedBTreeMap::new(),
            [0u8; 21],
            0,
            Block::default(),
        ).unwrap();

        let voter = [1u8; 21];
        let initial_tp = 1_000_000; // 1000 TRX in SUN
        client.voter_tp.try_insert(voter, initial_tp).unwrap();

        // Give voter votes exceeding TP: 800 TRX + 600 TRX = 1400 TRX total
        let mut voter_votes = BoundedBTreeMap::new();
        voter_votes.try_insert([2u8; 21], 800).unwrap(); // 800 TRX votes
        voter_votes.try_insert([3u8; 21], 600).unwrap(); // 600 TRX votes
        client.voter_votes.try_insert(voter, voter_votes).unwrap();

        // Decrease TP to 500 TRX (500,000 SUN)
        let tp_decrease = -500_000; // -500 TRX in SUN
        client.adjust_tron_power(voter, tp_decrease).unwrap();

        // Check final TP
        assert_eq!(client.voter_tp.get(&voter), Some(&500_000)); // 500 TRX remaining

        // Check that votes were scaled down proportionally
        let final_votes = client.voter_votes.get(&voter).unwrap();
        let candidate1_votes = final_votes.get(&[2u8; 21]).unwrap();
        let candidate2_votes = final_votes.get(&[3u8; 21]).unwrap();

        // Original: 800 + 600 = 1400 TRX total votes
        // New TP: 500 TRX (500/1400 ≈ 35.7% of original)
        // Expected: 800 * 500/1400 ≈ 285, 600 * 500/1400 ≈ 214
        // Due to floor division: 285 + 214 = 499 (slight under 500 due to rounding)
        assert_eq!(*candidate1_votes, 285);
        assert_eq!(*candidate2_votes, 214);
    }
}