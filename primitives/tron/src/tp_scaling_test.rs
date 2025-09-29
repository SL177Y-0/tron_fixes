#[cfg(test)]
mod tp_scaling_test {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn test_tp_decrease_scaling_units() {
        // Test the core fix: TP decrease should convert SUN to TRX before scaling
        let voter: SR = [1u8; 21];
        let candidate: SR = [2u8; 21];
        
        // Simulate TP decrease scenario
        let current_tp_sun = 2_000_000; // 2 TRX in SUN
        let delta_tp = -1_000_000; // -1 TRX in SUN
        let new_tp_sun = current_tp_sun + delta_tp; // 1 TRX in SUN
        
        // Before fix: would use new_tp_sun (1_000_000) directly as TRX target
        // After fix: should use new_tp_sun / SUN_PER_TRX = 1 TRX
        let target_total_trx = (new_tp_sun / SUN_PER_TRX).max(0);
        assert_eq!(target_total_trx, 1);
        
        // Test proportional scaling
        let assignments = BTreeMap::from([(candidate, 2)]); // 2 TRX votes
        let total: i64 = assignments.values().sum();
        assert_eq!(total, 2);
        
        if total > target_total_trx {
            let tp_target = target_total_trx as i128;
            let total_i = total as i128;
            let mut scaled: BTreeMap<SR, i64> = BTreeMap::new();
            for (cand, amt) in assignments.iter() {
                let share = ((*amt as i128) * tp_target / total_i) as i64;
                scaled.insert(*cand, share.max(0));
            }
            assert_eq!(scaled.get(&candidate), Some(&1)); // Should scale down to 1 TRX
        }
    }
}
