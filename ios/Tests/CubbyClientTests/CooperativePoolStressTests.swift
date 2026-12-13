import CubbyClient
import Foundation
import os
import Testing

@Suite("Cooperative Thread Pool & MainActor Responsiveness")
struct CooperativePoolStressTests {
    @Test func `heavy concurrent FFI load exceeding 2x activeProcessorCount never starves MainActor`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-stress")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let processorCount = max(2, ProcessInfo.processInfo.activeProcessorCount)
        let concurrentCalls = max(32, processorCount * 3)
        #expect(concurrentCalls > processorCount * 2)

        let mainActorLatenciesMs = OSAllocatedUnfairLock(initialState: [Double]())
        let coopPoolLatenciesMs = OSAllocatedUnfairLock(initialState: [Double]())

        // Warm up MainActor once before probing so t=0 parallel suite initialization does not skew
        // the first tick, while probing both the cooperative thread pool and MainActor during load.
        let mainActorProbeTask = Task {
            let clock = ContinuousClock()
            await MainActor.run {}
            for _ in 0..<7 {
                let start = clock.now
                await MainActor.run {
                    let elapsed = start.duration(to: clock.now)
                    let ms = Double(elapsed.components.seconds) * 1_000.0
                        + Double(elapsed.components.attoseconds) / 1e15
                    mainActorLatenciesMs.withLock { $0.append(ms) }
                }
                try? await Task.sleep(for: .milliseconds(5))
            }
        }

        // Cooperative-thread-pool probe: directly verifies > 2x activeProcessorCount Rust FFI calls
        // never starve Swift's fixed-size cooperative pool.
        let coopPoolProbeTask = Task {
            let clock = ContinuousClock()
            for _ in 0..<7 {
                let start = clock.now
                let elapsedMs = await Self.measureCooperativeHopMilliseconds(from: start, clock: clock)
                coopPoolLatenciesMs.withLock { $0.append(elapsedMs) }
                try? await Task.sleep(for: .milliseconds(5))
            }
        }

        // Fire > 2x activeProcessorCount concurrent real Rust FFI operations (reads + mutations + MCP).
        let completedCount = try await withThrowingTaskGroup(of: Int.self) { group in
            for idx in 0..<concurrentCalls {
                group.addTask {
                    switch idx % 5 {
                    case 0:
                        let today = try await client.today(dateOverride: "2026-03-16")
                        #expect(today.date == "2026-03-16")
                    case 1:
                        let status = try await client.syncStatus()
                        #expect(!status.vaultId.isEmpty)
                    case 2:
                        let tools = try await client.mcpListToolsJSON()
                        #expect(tools.contains("get_vault_overview"))
                    case 3:
                        let todo = try await client.createCalendarTodo(
                            CreateMobileTodoInput(
                                title: "Stress Todo \(idx)",
                                notes: nil,
                                dueDate: "2026-03-20",
                                eventId: nil
                            )
                        )
                        #expect(todo.title == "Stress Todo \(idx)")
                    default:
                        let search = try await client.searchVault(query: "Stress")
                        #expect(!search.isEmptyQuery)
                    }
                    return idx
                }
            }

            var count = 0
            for try await _ in group {
                count += 1
            }
            return count
        }

        await mainActorProbeTask.value
        await coopPoolProbeTask.value

        #expect(completedCount == concurrentCalls)

        let coopLatencies = coopPoolLatenciesMs.withLock { $0 }
        #expect(coopLatencies.count == 7)
        let coopMaxLatencyMs = coopLatencies.max() ?? .infinity
        #expect(coopMaxLatencyMs < 250.0)

        let mainLatencies = mainActorLatenciesMs.withLock { $0 }.sorted()
        #expect(mainLatencies.count == 7)
        let medianMainLatencyMs = mainLatencies[mainLatencies.count / 2]
        let maxMainLatencyMs = mainLatencies.last ?? .infinity
        #expect(medianMainLatencyMs < 250.0)
        #expect(maxMainLatencyMs < 2_000.0)

        let expectedTodos = (0..<concurrentCalls).filter { $0 % 5 == 3 }.count
        let month = try await client.calendarMonth(year: 2026, month: 3, todayOverride: "2026-03-16")
        #expect(month.todos.count == expectedTodos)
    }

    @concurrent
    private static func measureCooperativeHopMilliseconds(
        from start: ContinuousClock.Instant,
        clock: ContinuousClock
    ) async -> Double {
        let elapsed = start.duration(to: clock.now)
        return Double(elapsed.components.seconds) * 1_000.0
            + Double(elapsed.components.attoseconds) / 1e15
    }
}
