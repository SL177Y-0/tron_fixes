// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

import "@openzeppelin/contracts/governance/TimelockController.sol";

contract GovernanceTimelock is TimelockController {
    // 1 hour minimum delay (in seconds)
    uint256 public constant MIN_DELAY = 5; 
    
    // Parameters:
    // minDelay: 1 hour
    // proposers: List of addresses that can propose (will be set to Governor address)
    // executors: Empty array means anyone can execute
    // admin: Your EOA for initial setup (will renounce later)
    constructor(address[] memory proposers, address[] memory executors, address admin)
        TimelockController(MIN_DELAY, proposers, executors, admin)
    {}
}