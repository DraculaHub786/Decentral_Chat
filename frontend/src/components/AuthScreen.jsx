import React from 'react';
import { Icon } from './Icon.jsx';

export function AuthScreen() {
  return (
    <div id="loginScreen">
      <div className="login-ghost in">Build is on staging</div>
      <div className="login-ghost out">Looks great, shipping it</div>
      <button
        className="login-theme-btn"
        id="loginThemeToggleBtn"
        onClick={() => window.toggleTheme?.()}
        title="Toggle Dark/Light Theme"
        aria-label="Toggle Theme"
      >
        <span id="loginThemeIcon"><Icon name="sun" /></span>
      </button>

      <div className="login-container">
        <div className="logo-container">
          <div className="logo"><Icon name="lock" /></div>
          <h1 className="app-title">DecentralChat</h1>
          <p className="app-subtitle">Private messaging, owned by you</p>
        </div>

        <div className="login-box glass">
          <h2 id="authTitle">Welcome back</h2>
          <p className="auth-sub" id="authSubtitle">Sign in to continue</p>

          <div id="errorMessage" className="error-message" />
          <div id="successMessage" className="success-message" />

          <form id="authForm">
            <div className="form-group">
              <label>Username, email or phone</label>
              <div className="input-wrap">
                <span className="input-lead-icon" aria-hidden="true"><Icon name="user" /></span>
                <input type="text" id="username" placeholder="Enter username, email or phone" required />
              </div>
            </div>

            <div className="form-group">
              <label>Password</label>
              <div className="input-wrap">
                <span className="input-lead-icon" aria-hidden="true"><Icon name="lock" /></span>
                <input type="password" id="password" placeholder="Enter password" required />
                <button
                  type="button"
                  className="input-eye-btn"
                  id="togglePasswordBtn"
                  onClick={() => window.togglePasswordVisibility?.()}
                  title="Show password"
                  aria-label="Show password"
                >
                  <Icon name="eye" />
                </button>
              </div>
            </div>

            <div className="form-group" id="emailGroup" style={{ display: 'none' }}>
              <label>Email</label>
              <input type="email" id="email" placeholder="your@email.com" required />
            </div>

            <div className="form-group" id="phoneGroup" style={{ display: 'none' }}>
              <label>Phone</label>
              <div style={{ display: 'flex', gap: 10 }}>
                <select
                  id="countryCode"
                  style={{
                    width: 160,
                    padding: 14,
                    border: '1px solid var(--input-border)',
                    background: 'var(--input-bg)',
                    borderRadius: 12,
                    color: 'var(--text-primary)',
                    fontSize: 14,
                  }}
                >
                  <option value="">Select Country</option>
                </select>
                <input
                  type="tel"
                  id="phone"
                  placeholder="Phone number"
                  style={{ flex: 1 }}
                  pattern="[0-9]*"
                  inputMode="numeric"
                  required
                />
              </div>
              <div id="fullPhoneNumber" style={{ marginTop: 5, fontSize: 12, color: 'var(--text-muted)' }} />
            </div>

            <button type="button" className="btn-primary" id="authSubmitBtn" onClick={() => window.handleAuthSubmit?.()}>
              <span id="authBtnLoading" style={{ display: 'none' }} className="loading" />
              <span id="authBtnText">Sign in</span>
            </button>

            <div className="divider" style={{ margin: '20px 0' }}>
              <span />
              <span>or</span>
              <span />
            </div>

            <button type="button" className="btn-google" onClick={() => window.signInWithGoogle?.()}>
              <svg width="18" height="18" viewBox="0 0 18 18">
                <path fill="#4285F4" d="M17.64 9.2c0-.637-.057-1.251-.164-1.84H9v3.481h4.844c-.209 1.125-.843 2.078-1.796 2.717v2.258h2.908c1.702-1.567 2.684-3.874 2.684-6.615z" />
                <path fill="#34A853" d="M9 18c2.43 0 4.467-.806 5.956-2.184l-2.908-2.258c-.806.54-1.837.86-3.048.86-2.344 0-4.328-1.584-5.036-3.711H.957v2.332C2.438 15.983 5.482 18 9 18z" />
                <path fill="#FBBC05" d="M3.964 10.707c-.18-.54-.282-1.117-.282-1.707 0-.593.102-1.17.282-1.709V4.958H.957C.347 6.173 0 7.548 0 9c0 1.452.348 2.827.957 4.042l3.007-2.335z" />
                <path fill="#EA4335" d="M9 3.58c1.321 0 2.508.454 3.44 1.345l2.582-2.58C13.463.891 11.426 0 9 0 5.482 0 2.438 2.017.957 4.958L3.964 7.29C4.672 5.163 6.656 3.58 9 3.58z" />
              </svg>
              <span id="googleBtnText">Continue with Google</span>
              <span id="googleBtnLoading" style={{ display: 'none' }}>Loading...</span>
            </button>
          </form>

          <div className="toggle-mode">
            <span id="toggleText">New here? <a id="toggleLink">Create an account</a></span>
          </div>
        </div>
      </div>
    </div>
  );
}
