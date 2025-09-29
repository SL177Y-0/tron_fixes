// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

interface ITokenManagement {
    function tokenStates(address token) external view returns (
        bool isRegistered,
        bool depositsFrozen,
        bool withdrawalsFrozen
    );

    function isRegistered(address token) external view returns (bool);
    function isDepositFrozen(address token) external view returns (bool);
    function isWithdrawalFrozen(address token) external view returns (bool);
}
