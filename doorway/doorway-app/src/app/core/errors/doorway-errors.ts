/**
 * Doorway Error Hierarchy
 *
 * Typed error classes for different failure modes in the doorway admin system.
 * Enables proper error handling, recovery strategies, and user feedback.
 */

/**
 * Base error class for all doorway-related errors
 */
export abstract class DoorwayError extends Error {
  constructor(
    message: string,
    public readonly code: string,
    public readonly recoverable: boolean = false,
    public override readonly cause?: Error
  ) {
    super(message);
    this.name = this.constructor.name;
    Object.setPrototypeOf(this, new.target.prototype);
  }

  /**
   * Get user-friendly error message
   */
  abstract getUserMessage(): string;
}

/**
 * WebSocket connection errors
 */
export class WebSocketError extends DoorwayError {
  constructor(
    message: string,
    public readonly event?: Event,
    cause?: Error
  ) {
    super(message, 'WEBSOCKET_ERROR', true, cause);
  }

  getUserMessage(): string {
    return 'Real-time connection lost. Attempting to reconnect...';
  }
}

/**
 * Circuit breaker open (too many failures)
 */
export class CircuitBreakerOpenError extends DoorwayError {
  constructor(
    message: string,
    public readonly resetAfterMs: number,
    cause?: Error
  ) {
    super(message, 'CIRCUIT_BREAKER_OPEN', true, cause);
  }

  getUserMessage(): string {
    const seconds = Math.ceil(this.resetAfterMs / 1000);
    return `Service temporarily disabled due to repeated failures. Retry in ${seconds}s.`;
  }
}
