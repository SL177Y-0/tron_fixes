// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

contract DescriptionHasher {
    // Computes keccak256 hash of a user-supplied string
    function getDescriptionHash(string memory description) public pure returns (bytes32) {
        return keccak256(abi.encodePacked(description));
    }
}
