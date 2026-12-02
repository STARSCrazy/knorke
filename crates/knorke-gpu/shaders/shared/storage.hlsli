// Read-only storage buffers that work on every SDL GPU backend. SDL3 (3.4) binds a storage buffer on
// D3D12 as a raw view (R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW, no stride): a StructuredBuffer load
// in DXIL addresses it by element and reads element 0 for every index. DXIL therefore reads a
// ByteAddressBuffer with the element's byte offset, as shadercross's blobs do; SPIR-V keeps
// StructuredBuffer, so its blobs stay byte for byte as before. Element types must be made of
// 16-byte vectors (or otherwise lay out the same in std430 and packed): Load<T> reads packed.
//   STORAGE_BUFFER(T, name, slot, space)  declares `name`, bound at register(slot, space)
//   STORAGE_LOAD(T, name, i)              element i
#ifndef KNORKE_STORAGE_HLSLI
#define KNORKE_STORAGE_HLSLI

#ifdef __spirv__
#define STORAGE_BUFFER(T, name, slot, space) StructuredBuffer<T> name : register(slot, space)
#define STORAGE_LOAD(T, name, i) name[i]
#else
#define STORAGE_BUFFER(T, name, slot, space) ByteAddressBuffer name : register(slot, space)
#define STORAGE_LOAD(T, name, i) name.Load<T>((i) * sizeof(T))
#endif

#endif
