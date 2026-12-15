import CubbyShareStaging
import Foundation
import Observation

public enum ShareSheetState: Equatable, Sendable {
    case choosingDestination(itemCount: Int)
    case staging(itemCount: Int, destination: ShareStagingDestination)
    case completed(stagedCount: Int, failedCount: Int, destination: ShareStagingDestination)
    case failed(message: String)
}

@Observable
public final class ShareSheetModel {
    public private(set) var state: ShareSheetState = .staging(itemCount: 0, destination: .inbox)
    public private(set) var selectedDestination: ShareStagingDestination = .inbox
    public private(set) var selectedClassroomActivityId: String?
    public private(set) var recentActivities: [ShareRecentActivity] = []
    public private(set) var stickyTodayActivityId: String?
    public private(set) var itemCount: Int = 0

    public init() {}

    public func presentInitialRoute(
        batchKind: ShareBatchContentKind,
        itemCount: Int,
        snapshot: ShareRecentActivitiesSnapshot?,
        todayISO: String = ShareStagingStore.currentGregorianISODate()
    ) {
        self.itemCount = itemCount
        self.recentActivities = snapshot?.activities ?? []
        let stickyId = snapshot?.stickyActivityId(forToday: todayISO)
        self.stickyTodayActivityId = stickyId

        switch batchKind {
        case .imageOnly:
            self.selectedClassroomActivityId = stickyId
            self.selectedDestination = .classroomPhoto(activityId: stickyId)
            self.state = .choosingDestination(itemCount: itemCount)
        case .nonImageOrMixed:
            self.selectedDestination = .inbox
            self.state = .staging(itemCount: itemCount, destination: .inbox)
        }
    }

    public func selectClassroomPhotos(activityId: String?) {
        selectedClassroomActivityId = activityId
        selectedDestination = .classroomPhoto(activityId: activityId)
    }

    public func selectInboxDestination() {
        selectedDestination = .inbox
    }

    public func beginStaging() {
        state = .staging(itemCount: itemCount, destination: selectedDestination)
    }

    public func begin(itemCount: Int, destination: ShareStagingDestination = .inbox) {
        self.itemCount = itemCount
        self.selectedDestination = destination
        state = .staging(itemCount: itemCount, destination: destination)
    }

    public func complete(
        summary: ShareExtensionIngestSummary,
        destination: ShareStagingDestination? = nil
    ) {
        let resolvedDestination = destination ?? selectedDestination
        if summary.stagedManifests.isEmpty && summary.failedCount > 0 {
            let targetName = resolvedDestination == .inbox ? "Cubby Inbox" : "Classroom Photos"
            state = .failed(message: "Could not copy the shared file into \(targetName).")
        } else {
            state = .completed(
                stagedCount: summary.stagedManifests.count,
                failedCount: summary.failedCount,
                destination: resolvedDestination
            )
        }
    }

    public func fail(message: String) {
        state = .failed(message: message)
    }
}
