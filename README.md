# Virtqueue

One of the key milestones early in my research will be building a DST harness
for para-virtualized devices. These devices make heavy use of virtqueues for
performance. Naturally, before building the harness, I want to make sure I
understand how these queues work so I can understand where the non-determinism
lives. This repo is my hand written attempt to make a virtqueue from scratch
without looking at any other sources.

## Goal

I am not trying to write a robust production ready virtqueue, the virtqueue I'll
be building the harness for already exists under
[rustvmm](https://github.com/rust-vmm/rust-vmm/tree/main/vm-virtio). My goal is
to write enough of a virtqueue according to the
[spec](https://docs.oasis-open.org/virtio/virtio/v1.1/csprd01/virtio-v1.1-csprd01.html#x1-90002)
that I feel convertable converting the existing rustvmm implementation to use
[loom](https://docs.rs/loom/latest/loom/) primitives to check for concurrency
issues. Once this is done, I'll write a full DST harness for the rustvmm virtio.

## Harness

The harness, or more specifically the scheduler, needs to be able to take
control at each synchronization point and pick a different thread to run. I want
to design it in a way similar to how loom does it, where we just replace the
synchronization primitives with our own versions. The design for our scheduler
takes inspiration from [CHESS](https://dl.acm.org/doi/10.5555/1855741.1855760).
It's implemented in userspace, it yields before synchronization instructions,
and it chooses the next thread to make progress.
