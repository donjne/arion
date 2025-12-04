// SPDX-License-Identifier: MIT
pragma solidity ^0.8.19;

import "@openzeppelin/contracts/token/ERC20/IERC20.sol";
import "@openzeppelin/contracts/access/Ownable.sol";

interface IPool {
    function supply(address asset, uint256 amount, address onBehalfOf, uint16 referralCode) external;
    function withdraw(address asset, uint256 amount, address to) external returns (uint256);
}

interface IWETH {
    function deposit() external payable;
    function withdraw(uint256) external;
}

contract PrivateVault is Ownable {
    IERC20 public immutable WETH;
    IERC20 public immutable aWETH;
    IPool public immutable aavePool;
    
    struct Position {
        uint256 ethAmount;
        uint256 wethAmount;
        uint256 aWethAmount;
        uint256 depositTime;
        bool active;
    }
    
    mapping(bytes32 => Position) public positions;
    uint256 public totalPositions;
    
    event PositionCreated(bytes32 indexed positionId, uint256 ethAmount, uint256 wethAmount, uint256 aWethAmount);
    event PositionClosed(bytes32 indexed positionId, uint256 wethWithdrawn, uint256 ethReturned);
    
    constructor(
        address _weth,
        address _aWeth,
        address _aavePool
    ) Ownable(msg.sender) {
        WETH = IERC20(_weth);
        aWETH = IERC20(_aWeth);
        aavePool = IPool(_aavePool);
    }
    
    receive() external payable {}
    
    function createPosition(
        bytes32 positionId,
        uint256 minWethOut
    ) external payable onlyOwner returns (uint256 wethAmount, uint256 aWethAmount) {
        require(!positions[positionId].active, "Position exists");
        require(msg.value > 0, "Must send ETH");
        
        uint256 ethAmount = msg.value;
        
        // Wrap ETH to WETH (1:1 ratio)
        IWETH(address(WETH)).deposit{value: ethAmount}();
        wethAmount = ethAmount;
        require(wethAmount >= minWethOut, "Slippage too high");
        
        // Deposit WETH to Aave
        aWethAmount = _depositToAave(wethAmount);
        
        positions[positionId] = Position({
            ethAmount: ethAmount,
            wethAmount: wethAmount,
            aWethAmount: aWethAmount,
            depositTime: block.timestamp,
            active: true
        });
        
        totalPositions++;
        
        emit PositionCreated(positionId, ethAmount, wethAmount, aWethAmount);
        return (wethAmount, aWethAmount);
    }
    
    function closePosition(
        bytes32 positionId,
        address payable recipient,
        uint256 minEthOut
    ) external onlyOwner returns (uint256 ethReturned) {
        Position storage position = positions[positionId];
        require(position.active, "Position not active");
        
        uint256 aWethAmount = position.aWethAmount;
        position.active = false;
        totalPositions--;
        
        // Withdraw WETH from Aave
        uint256 wethWithdrawn = aavePool.withdraw(address(WETH), aWethAmount, address(this));
        
        // Unwrap WETH to ETH (1:1 ratio)
        IWETH(address(WETH)).withdraw(wethWithdrawn);
        ethReturned = wethWithdrawn;
        require(ethReturned >= minEthOut, "Slippage too high");
        
        // Send ETH to recipient
        (bool success, ) = recipient.call{value: ethReturned}("");
        require(success, "ETH transfer failed");
        
        emit PositionClosed(positionId, wethWithdrawn, ethReturned);
        return ethReturned;
    }
    
    function _depositToAave(uint256 amount) internal returns (uint256 aTokenAmount) {
        WETH.approve(address(aavePool), amount);
        uint256 balanceBefore = aWETH.balanceOf(address(this));
        aavePool.supply(address(WETH), amount, address(this), 0);
        uint256 balanceAfter = aWETH.balanceOf(address(this));
        return balanceAfter - balanceBefore;
    }
    
    function getPosition(bytes32 positionId) external view returns (Position memory) {
        return positions[positionId];
    }
    
    function getPositionValue(bytes32 positionId) external view returns (uint256) {
        Position memory position = positions[positionId];
        return position.active ? position.aWethAmount : 0;
    }
    
    function emergencyWithdraw(address token, uint256 amount, address to) external onlyOwner {
        require(IERC20(token).transfer(to, amount), "Emergency withdraw failed");
    }
    
    function emergencyWithdrawETH(address payable to, uint256 amount) external onlyOwner {
        (bool success, ) = to.call{value: amount}("");
        require(success, "ETH transfer failed");
    }
}