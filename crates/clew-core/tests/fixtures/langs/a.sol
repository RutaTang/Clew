// SPDX-License-Identifier: MIT
pragma solidity ^0.8.24;

import {Math as M} from "./lib/Math.sol";

/// A share of the vault, a number of its own kind.
type Shares is uint256;

// The fee, in basis points.
uint256 constant FEE_BPS = 30;

/// The caller may not do this.
error Unauthorized(address caller);

/// The fee a deposit of `amount` pays.
function feeOf(uint256 amount) pure returns (uint256) {
    return (amount * FEE_BPS) / 10_000;
}

/// @title What a vault offers.
interface IVault {
    event Deposited(address indexed who, uint256 amount);

    /// @notice Deposits the ether sent.
    function deposit() external payable;

    function balanceOf(address who) external view returns (uint256);
}

/// @dev Something with an owner.
abstract contract Owned {
    address public owner;

    constructor(address owner_) {
        owner = owner_;
    }

    modifier onlyOwner() {
        if (msg.sender != owner) revert Unauthorized(msg.sender);
        _;
    }

    function _open() internal view virtual returns (bool) {
        return owner != address(0);
    }
}

library Ledger {
    struct Entry {
        address who;
        uint256 amount;
    }

    function total(Entry[] storage entries) internal view returns (uint256 sum) {
        for (uint256 i = 0; i < entries.length; ) {
            sum += entries[i].amount;
            unchecked { ++i; }
        }
    }
}

/// @title A vault that holds ether for its owner.
/// @author Clew
/// @notice Takes deposits; only the owner withdraws.
contract Vault is Owned, IVault {
    using Ledger for Ledger.Entry[];

    enum State { Open, Closed }

    State public state;
    Ledger.Entry[] private entries;
    mapping(address => uint256) private balances;

    constructor() Owned(msg.sender) {}

    /// @inheritdoc IVault
    function deposit() public payable override {
        uint256 fee = feeOf(msg.value);
        balances[msg.sender] += msg.value - fee;
        entries.push(Ledger.Entry(msg.sender, msg.value));
        emit Deposited(msg.sender, msg.value);
    }

    function balanceOf(address who) external view returns (uint256) {
        return balances[who];
    }

    /// @notice Sends what the vault holds.
    /// @param to Where the ether goes.
    /// @return sent Whether it went.
    function withdraw(address payable to) external onlyOwner returns (bool sent) {
        uint256 amount = M.min(entries.total(), address(this).balance);
        (sent, ) = to.call{value: amount}("");
    }

    function shares() external view returns (Shares) {
        return Shares.wrap(balances[msg.sender]);
    }

    function _open() internal view override returns (bool) {
        return super._open() && state == State.Open;
    }

    receive() external payable {
        deposit();
    }
}

contract VaultTest {
    Vault vault;

    function setUp() public {
        vault = new Vault();
    }

    function test_Deposit() public {
        vault.deposit{value: 1 ether}();
        require(vault.balanceOf(address(this)) > 0, "no balance");
    }

    function testFuzz_Fee(uint96 amount) public pure {
        assert(feeOf(amount) <= amount);
    }

    function invariant_Open() public view {
        assert(vault.state() == Vault.State.Open);
    }
}
