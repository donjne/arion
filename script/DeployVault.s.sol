// SPDX-License-Identifier: MIT
pragma solidity ^0.8.19;

import "forge-std/Script.sol";
import "../src/PrivateVault.sol";

contract DeployVault is Script {
    // Base Mainnet Addresses
    address constant WETH = 0x4200000000000000000000000000000000000006;
    address constant AWETH = 0xD4a0e0b9149BCee3C920d2E00b5dE09138fd8bb7;
    address constant AAVE_POOL = 0xA238Dd80C259a72e81d7e4664a9801593F98d1c5;
    
    function run() external {
        uint256 deployerPrivateKey = vm.envUint("PRIVATE_KEY");
        
        vm.startBroadcast(deployerPrivateKey);
        
        PrivateVault vault = new PrivateVault(
            WETH,
            AWETH,
            AAVE_POOL
        );
        
        console.log("PrivateVault deployed on Base at:", address(vault));
        
        vm.stopBroadcast();
    }
}