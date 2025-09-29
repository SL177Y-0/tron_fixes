import { JsonRpcProvider, keccak256, AbiCoder } from "ethers";

const provider = new JsonRpcProvider("https://bsc-testnet.public.blastapi.io");
const contractAddress = "0x297A8AC7bA0af5f500c9292807cfE179daF6425B";

const abiCoder = AbiCoder.defaultAbiCoder();

function toAddress(hex) {
  // Last 20 bytes as Ethereum address
  return "0x" + hex.slice(-40);
}

// Decode packed amount + nonce for InwardRemittance (slot + 2)
function decodeAmountNonce(packedHex) {
  const packed = BigInt(packedHex);
  const amount = packed & ((BigInt(1) << BigInt(128)) - BigInt(1));          // lower 128 bits
  const nonce = (packed >> BigInt(128)) & ((BigInt(1) << BigInt(64)) - BigInt(1)); // next 64 bits
  return { amount: amount.toString(), nonce: nonce.toString() };
}

async function decodeInwardRemittance(index) {
  const baseSlot = keccak256(abiCoder.encode(["uint256", "uint256"], [index, 13]));

  // slot baseSlot + 0: beneficiary address (last 20 bytes)
  const benHex = await provider.getStorage(contractAddress, baseSlot);
  const beneficiary = toAddress(benHex);

  // slot baseSlot + 1: token_address address
  const tokenSlot = BigInt(baseSlot) + BigInt(1);
  const tokenHex = await provider.getStorage(contractAddress, "0x" + tokenSlot.toString(16));
  const token_address = toAddress(tokenHex);

  // slot baseSlot + 2: packed amount (uint128) + nonce (uint64)
  const amountNonceSlot = BigInt(baseSlot) + BigInt(2);
  const amountNonceHex = await provider.getStorage(contractAddress, "0x" + amountNonceSlot.toString(16));
  const { amount, nonce } = decodeAmountNonce(amountNonceHex);

  return { beneficiary, token_address, amount, nonce };
}

async function decodeOutwardRemittance(index) {
  const baseSlot = keccak256(abiCoder.encode(["uint256", "uint256"], [index, 12]));

  // slot baseSlot + 0: beneficiary address
  const benHex = await provider.getStorage(contractAddress, baseSlot);
  const beneficiary = toAddress(benHex);

  // slot baseSlot + 1: token_address address
  const tokenSlot = BigInt(baseSlot) + BigInt(1);
  const tokenHex = await provider.getStorage(contractAddress, "0x" + tokenSlot.toString(16));
  const token_address = toAddress(tokenHex);

  // slot baseSlot + 2: uint256 amount
  const amountSlot = BigInt(baseSlot) + BigInt(2);
  const amountHex = await provider.getStorage(contractAddress, "0x" + amountSlot.toString(16));
  const amount = BigInt(amountHex).toString();

  // slot baseSlot + 3: uint64 nonce (padded)
  const nonceSlot = BigInt(baseSlot) + BigInt(3);
  const nonceHex = await provider.getStorage(contractAddress, "0x" + nonceSlot.toString(16));
  const nonce = BigInt(nonceHex).toString();

  return { beneficiary, token_address, amount, nonce };
}

async function main() {
  for (let i = 0; i < 4; i++) {
    const inward = await decodeInwardRemittance(i);
    console.log(`InwardRemittance [${i}]:`, inward);

    const outward = await decodeOutwardRemittance(i);
    console.log(`OutwardRemittance [${i}]:`, outward);

    console.log("-------------------------");
  }
}

main();

