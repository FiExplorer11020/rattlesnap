import asyncio
from dataclasses import dataclass


@dataclass
class Task:
    name: str
    retries: int = 3


async def run(task: Task, client) -> str:
    """Retry with exponential backoff."""
    for attempt in range(task.retries):
        try:
            return await client.call(task.name)
        except TimeoutError:
            await asyncio.sleep(2 ** attempt)  # 1s, 2s, 4s
    raise RuntimeError(f"{task.name} failed")
