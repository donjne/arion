// SPDX-License-Identifier: MIT
pragma solidity ^0.8.19;

import "forge-std/Test.sol";
import "../src/PrivateVault.sol";

contract PrivateVaultBaseForkTest is Test {
    PrivateVault public vault;
    
    // Base Mainnet Addresses
    address constant WETH = 0x4200000000000000000000000000000000000006;
    address constant AWETH = 0xD4a0e0b9149BCee3C920d2E00b5dE09138fd8bb7;
    address constant AAVE_POOL = 0xA238Dd80C259a72e81d7e4664a9801593F98d1c5;
    
    address owner;
    address payable user;
    
    function setUp() public {
        vm.createSelectFork("https://mainnet.base.org");
        
        owner = address(this);
        user = payable(address(0x123));
        
        vault = new PrivateVault(WETH, AWETH, AAVE_POOL);
        
        console.log("Vault deployed at:", address(vault));
        console.log("Testing on Base fork");
    }
    
    function testCreatePositionWithETH() public {
        uint256 ethAmount = 0.1 ether;
        
        // Fund owner with ETH
        vm.deal(owner, ethAmount);
        
        console.log("Owner ETH balance:", owner.balance);
        
        bytes32 positionId = keccak256("test-position-1");
        
        console.log("Creating position with", ethAmount, "ETH");
        
        (uint256 wethAmount, uint256 aWethAmount) = vault.createPosition{value: ethAmount}(
            positionId,
            0
        );
        
        console.log("Position created!");
        console.log("ETH sent:", ethAmount);
        console.log("WETH wrapped:", wethAmount);
        console.log("aWETH received:", aWethAmount);
        
        // Verify position
        (uint256 eth, uint256 weth, uint256 aWeth, uint256 depositTime, bool active) = vault.positions(positionId);
        
        assertEq(eth, ethAmount);
        assertEq(weth, wethAmount);
        assertGt(aWeth, 0, "Should receive aWETH");
        assertTrue(active);
        assertEq(vault.totalPositions(), 1);
        
        console.log("Position is now earning yield on Aave!");
    }
    
    function testClosePosition() public {
        uint256 ethAmount = 0.1 ether;
        vm.deal(owner, ethAmount);
        
        bytes32 positionId = keccak256("test-position-2");
        vault.createPosition{value: ethAmount}(positionId, 0);
        
        console.log("Position created, now closing...");
        
        // Record user's balance BEFORE withdrawal
        uint256 userBalanceBefore = user.balance;
        
        // Fast forward time to accrue interest
        vm.warp(block.timestamp + 90 days);
        
        uint256 ethReturned = vault.closePosition(positionId, user, 0);
        
        console.log("ETH returned:", ethReturned);
        console.log("User ETH balance before:", userBalanceBefore);
        console.log("User ETH balance after:", user.balance);
        
        // User should receive exactly what was returned (plus any dust they already had)
        assertEq(user.balance - userBalanceBefore, ethReturned, "User should receive exactly what was returned");
        
        // Should get back at least 99.9% (accounting for potential fees)
        assertGe(ethReturned, (ethAmount * 999) / 1000, "Should get back at least 99.9%");
        
        assertEq(vault.totalPositions(), 0);
        
        // Verify position is closed
        (, , , , bool active) = vault.positions(positionId);
        assertFalse(active);
        
        console.log("Position closed successfully!");
        if (ethReturned > ethAmount) {
            console.log("Interest earned:", ethReturned - ethAmount);
        }
    }
    
    function testGetPositionValue() public {
        uint256 ethAmount = 0.1 ether;
        vm.deal(owner, ethAmount);
        
        bytes32 positionId = keccak256("test-position-3");
        vault.createPosition{value: ethAmount}(positionId, 0);
        
        uint256 value = vault.getPositionValue(positionId);
        
        console.log("Position value (aWETH):", value);
        
        assertGt(value, 0, "Position should have value");
    }
    
    function testCannotCreateDuplicatePosition() public {
        uint256 ethAmount = 0.1 ether;
        vm.deal(owner, ethAmount * 2);
        
        bytes32 positionId = keccak256("duplicate-test");
        vault.createPosition{value: ethAmount}(positionId, 0);
        
        vm.expectRevert("Position exists");
        vault.createPosition{value: ethAmount}(positionId, 0);
    }
    
    function testCannotCloseInactivePosition() public {
        bytes32 positionId = keccak256("non-existent");
        
        vm.expectRevert("Position not active");
        vault.closePosition(positionId, user, 0);
    }
}
