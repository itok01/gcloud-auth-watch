import Foundation

enum HealthState: String, Codable, Sendable {
    case valid = "valid"
    case expiringSoon = "expiring_soon"
    case expired = "expired"
    case missing = "missing"
    case error = "error"

    var labelJa: String {
        switch self {
        case .valid:
            return "有効"
        case .expiringSoon:
            return "まもなく期限切れ"
        case .expired:
            return "期限切れ (要再認証)"
        case .missing:
            return "未設定"
        case .error:
            return "確認エラー"
        }
    }
}

struct ComponentStatus: Codable, Sendable {
    let state: HealthState
    let errorCode: String?
    let message: String
}

struct StatusReport: Codable, Sendable {
    let status: HealthState
    let adc: ComponentStatus
    let cli: ComponentStatus?
    let adcType: String?
    let activeConfig: String
    let account: String?
    let project: String?
    let quotaProject: String?
    let adcPath: String
    let gcloudPath: String?
    let lastAuthenticatedAt: String?
    let elapsedSeconds: Int?
    let sessionHours: Int
    let estimatedRemainingSeconds: Int?
    let checkedAt: String
}
