# ADR 17: Announcing the owner

Status: accepted. 2027-01-01

## Context

Others can write to the owner only if they know the public key. MeshCore sends it in an
advert, with the name and a signature. Its devices for people do that only when the user
asks for it. Repeaters do it on a timer
([FAQ](https://github.com/meshcore-dev/MeshCore/blob/main/docs/faq.md), 2.4).

## Decision

- **Only on request**, as in MeshCore: Mesh, page Radio, Announced. Mesh also offers it
  once after the first set-up, see [ADR 18](0018-regions.md). A timer would use the
  airtime of everybody.
- **The user chooses how far**: "Nearby" reaches those who hear the device, and
  "Everybody" is passed on by the whole network.
- **No position** is given, only the name.
- **The time in it is an estimate**, see [ADR 14](0014-sending.md), and later than in the
  one before, also after a restart. Others ignore an advert that is not. At first it
  waited until somebody had told the time. On the device nobody did for minutes, so
  nothing was sent.
- The signature needs `hazmat` of `ed25519-dalek`, because MeshCore keeps the private
  key only after hashing. That function is dangerous with a foreign public key, so
  `Identity` checks that both belong together.

## Consequences

- If the estimate is too low, whoever heard a later advert of the owner before, from
  MeshCore, ignores this one, and the device does not notice. Everybody else accepts it.
