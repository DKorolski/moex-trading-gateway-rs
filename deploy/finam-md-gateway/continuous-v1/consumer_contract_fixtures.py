"""Executable contract examples ONLY. No Redis client/model/checkpoint implementation."""
from datetime import date

def previous_session(today, sessions, profile):
    if profile not in ('weekday-only', 'DSVD-aware'):
        raise ValueError('unknown context profile')
    eligible = [s['date'] for s in sessions if s['date'] < today and s['production_allowed']
        and s['actually_traded'] and (profile == 'DSVD-aware' or date.fromisoformat(s['date']).weekday() < 5)]
    return max(eligible) if eligible else None

def admission(*, close_ms, checked_ms, post_readback_receipt_ms, delivered_ms, receipt_durable,
              observed_live, checkpoint_gap, context_retained):
    if checkpoint_gap or not context_retained:
        return 'CONTEXT_HOLD_RESEED_OR_VERIFIED_ARCHIVE'
    if post_readback_receipt_ms is None or not receipt_durable:
        return 'RECEIPT_MISSING_NOT_LIVE'
    if not close_ms <= checked_ms <= post_readback_receipt_ms <= delivered_ms:
        return 'INVALID_TIME_ORDER'
    if not observed_live or delivered_ms > close_ms+2000:
        return 'LATE_RECOVERY_CONTEXT_ONLY'
    return 'TIMELY_LIVE'
