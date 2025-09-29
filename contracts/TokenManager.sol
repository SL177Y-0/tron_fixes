// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

import "@openzeppelin/contracts/access/AccessControl.sol";

contract TokenManagement is AccessControl {
    bytes32 public constant GOVERNANCE_ROLE = keccak256("GOVERNANCE_ROLE");

    struct TokenState {
        bool isRegistered;
        bool depositsFrozen;
        bool withdrawalsFrozen;
    }

    mapping(address => TokenState) public tokenStates;
    address[] public registeredTokens;

    // Events
    event TokenRegistered(address indexed token);
    event TokenDepositFrozen(address indexed token);
    event TokenDepositUnfrozen(address indexed token);
    event TokenWithdrawalFrozen(address indexed token);
    event TokenWithdrawalUnfrozen(address indexed token);
    event TokenFrozen(address indexed token);
    event TokenUnfrozen(address indexed token);
    event TokenStateChanged(address indexed token, bool depositsFrozen, bool withdrawalsFrozen);

    constructor(address timelock) {
        require(timelock != address(0), "Invalid timelock");
        _grantRole(GOVERNANCE_ROLE, timelock);
        _setRoleAdmin(GOVERNANCE_ROLE, GOVERNANCE_ROLE);
    }

    // Governance-Only Actions
    function registerForeignToken(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(token != address(0), "Invalid token");
        require(!tokenStates[token].isRegistered, "Already registered");

        tokenStates[token] = TokenState({
            isRegistered: true,
            depositsFrozen: false,
            withdrawalsFrozen: false
        });

        registeredTokens.push(token);
        emit TokenRegistered(token);
    }

    function freezeTokenDeposits(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].depositsFrozen = true;
        emit TokenDepositFrozen(token);
        emit TokenStateChanged(token, true, tokenStates[token].withdrawalsFrozen);
    }

    function unfreezeTokenDeposits(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].depositsFrozen = false;
        emit TokenDepositUnfrozen(token);
        emit TokenStateChanged(token, false, tokenStates[token].withdrawalsFrozen);
    }

    function freezeTokenWithdrawals(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].withdrawalsFrozen = true;
        emit TokenWithdrawalFrozen(token);
        emit TokenStateChanged(token, tokenStates[token].depositsFrozen, true);
    }

    function unfreezeTokenWithdrawals(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].withdrawalsFrozen = false;
        emit TokenWithdrawalUnfrozen(token);
        emit TokenStateChanged(token, tokenStates[token].depositsFrozen, false);
    }

    function freezeToken(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].depositsFrozen = true;
        tokenStates[token].withdrawalsFrozen = true;
        emit TokenFrozen(token);
        emit TokenStateChanged(token, true, true);
    }

    function unfreezeToken(address token) external onlyRole(GOVERNANCE_ROLE) {
        require(tokenStates[token].isRegistered, "Not registered");
        tokenStates[token].depositsFrozen = false;
        tokenStates[token].withdrawalsFrozen = false;
        emit TokenUnfrozen(token);
        emit TokenStateChanged(token, false, false);
    }

    // Helper Views
    function isRegistered(address token) external view returns (bool) {
        return tokenStates[token].isRegistered;
    }

    function isDepositFrozen(address token) external view returns (bool) {
        return tokenStates[token].depositsFrozen;
    }

    function isWithdrawalFrozen(address token) external view returns (bool) {
        return tokenStates[token].withdrawalsFrozen;
    }

    function isTokenFrozen(address token) external view returns (bool) {
        return tokenStates[token].depositsFrozen && tokenStates[token].withdrawalsFrozen;
    }

    function canDeposit(address token) external view returns (bool) {
        return tokenStates[token].isRegistered && !tokenStates[token].depositsFrozen;
    }

    function canWithdraw(address token) external view returns (bool) {
        return tokenStates[token].isRegistered && !tokenStates[token].withdrawalsFrozen;
    }

    function getAllRegisteredTokens() external view returns (address[] memory) {
        return registeredTokens;
    }
}
