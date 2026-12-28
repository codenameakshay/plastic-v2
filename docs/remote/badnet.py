#!/usr/bin/env python3
"""A bad network between a phone and the service, on this Mac only.

  badnet.py <listen-port> <service-port> [--delay ms] [--mbit n] [--cut seconds] [--stall seconds:length]

--delay   one-way delay, so a round trip takes twice as long
--mbit    speed limit for each direction of each connection
--cut     closes every connection each time this many seconds pass
--stall   every <seconds>, passes nothing for <length> seconds, as in a tunnel or a lift

Point a phone at <listen-port>: change the port in the scripted phone's phone.json, or the p= in a pairing link.
"""
import argparse, asyncio, time

args = argparse.ArgumentParser()
args.add_argument("listen", type=int)
args.add_argument("service", type=int)
args.add_argument("--delay", type=float, default=0)
args.add_argument("--mbit", type=float, default=0)
args.add_argument("--cut", type=float, default=0)
args.add_argument("--stall", default="")
args = args.parse_args()
every, length = map(float, args.stall.split(":")) if args.stall else (0, 0)
began, writers = time.monotonic(), set()


async def pump(reader, writer):
    line = asyncio.Queue(256)

    async def send():
        free = 0.0
        while (entry := await line.get()) is not None:
            arrived, data = entry
            now = time.monotonic()
            free = max(free, now) + (len(data) * 8 / args.mbit / 1e6 if args.mbit else 0)
            due = max(free, arrived + args.delay / 1e3)
            if every and (into := (due - began) % (every + length)) > every:
                due += every + length - into
            await asyncio.sleep(max(0, due - now))
            writer.write(data)
            await writer.drain()
        writer.write_eof()

    sender = asyncio.create_task(send())
    try:
        while data := await reader.read(16384):
            await line.put((time.monotonic(), data))
        await line.put(None)
        await sender
    except (OSError, RuntimeError):
        pass
    finally:
        sender.cancel()


async def serve(reader, writer):
    try:
        there, back = await asyncio.open_connection("127.0.0.1", args.service)
    except OSError:
        return writer.close()
    writers.update((writer, back))
    await asyncio.gather(pump(reader, back), pump(there, writer))
    for side in (writer, back):
        writers.discard(side)
        side.close()


async def main():
    server = await asyncio.start_server(serve, "127.0.0.1", args.listen)
    while args.cut:
        await asyncio.sleep(args.cut)
        print(f"{time.monotonic() - began:.1f} s: cutting {len(writers) // 2} connections", flush=True)
        for side in list(writers):
            side.transport.abort()
    await server.serve_forever()


try:
    asyncio.run(main())
except KeyboardInterrupt:
    pass
