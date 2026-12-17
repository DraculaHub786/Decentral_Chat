import React from 'react';
import { Icon } from './Icon.jsx';

export function Sidebar() {
  return (
    <div className="sidebar" id="sidebar">
      <div id="chatsSidebarPanel" className="sidebar-panel active">
        <div className="sidebar-header">
          <div className="sidebar-header-top">
            <h2 className="sidebar-title">Chats</h2>
            <div className="sidebar-header-actions">
              <button className="icon-btn new-chat-btn" onClick={() => window.openNewChat?.()} title="New Chat" aria-label="New Chat">
                <Icon name="plus" style={{ width: 19, height: 19 }} />
              </button>
              <button className="icon-btn user-menu-btn" onClick={() => window.showUserMenu?.()} title="Menu" aria-label="Open user menu">
                <Icon name="more" />
              </button>
            </div>
          </div>

          <div className="user-profile" id="userProfileBar" onClick={() => window.openProfileSettings?.()} title="Click to view & edit Profile / Settings">
            <div className="avatar" id="userAvatar"><Icon name="user" /></div>
            <div className="user-info">
              <h3 id="currentUsername">User</h3>
              <p className="user-role" id="userRole">Online</p>
            </div>
            <button
              className="user-profile-settings-btn"
              title="Open Settings"
              onClick={(e) => {
                e.stopPropagation();
                window.openProfileSettings?.();
              }}
              aria-label="Open Settings"
            >
              <Icon name="sliders" />
            </button>
          </div>

          <div className="search-box">
            <span className="search-icon"><Icon name="search" /></span>
            <input type="text" id="searchContacts" placeholder="Search chats..." onInput={(e) => window.searchContacts?.(e.target.value)} />
          </div>

          <div className="chat-filters" id="chatFilters">
            <button className="chat-filter-chip active" data-filter="all" onClick={() => window.filterChatList?.('all')}>All</button>
            <button className="chat-filter-chip" data-filter="direct" onClick={() => window.filterChatList?.('direct')}>Direct</button>
            <button className="chat-filter-chip" data-filter="group" onClick={() => window.filterChatList?.('group')}>Groups</button>
            <button className="chat-filter-chip" data-filter="unread" onClick={() => window.filterChatList?.('unread')}>Unread</button>
          </div>
        </div>

        <div className="action-buttons">
          <button className="action-btn" onClick={() => window.openNewChat?.()}>
            <Icon name="plus" /> New Chat
          </button>
          <button className="action-btn" onClick={() => window.openCreateGroup?.()}>
            <Icon name="users" /> New Group
          </button>
          <button className="action-btn" onClick={() => window.openAddContact?.()}>
            <Icon name="user" /> Add Contact
          </button>
        </div>

        <div className="contacts-list" id="contactsList" />
      </div>

      <div id="contactsSidebarPanel" className="sidebar-panel" style={{ display: 'none' }}>
        <div className="sidebar-header">
          <div className="sidebar-header-top">
            <h2 className="sidebar-title">Contacts</h2>
            <div className="sidebar-header-actions">
              <button className="icon-btn new-chat-btn" onClick={() => window.openAddContact?.()} title="Add Contact" aria-label="Add Contact">
                <Icon name="plus" style={{ width: 19, height: 19 }} />
              </button>
            </div>
          </div>
          <div className="search-box" style={{ marginBottom: 10 }}>
            <span className="search-icon"><Icon name="search" /></span>
            <input type="text" id="searchContactsPage" placeholder="Search contacts" onInput={(e) => window.filterContactsPage?.(e.target.value)} />
          </div>
        </div>
        <div className="contacts-list" id="contactsPageList" />
      </div>

      <div id="callsSidebarPanel" className="sidebar-panel" style={{ display: 'none' }}>
        <div className="sidebar-header">
          <div className="sidebar-header-top">
            <h2 className="sidebar-title">Calls</h2>
            <div className="sidebar-header-actions">
              <button className="icon-btn new-chat-btn" onClick={() => window.openNewChat?.()} title="Start Call from Contacts" aria-label="New Call">
                <Icon name="plus" style={{ width: 19, height: 19 }} />
              </button>
            </div>
          </div>
          <div className="search-box" style={{ marginBottom: 10 }}>
            <span className="search-icon"><Icon name="search" /></span>
            <input type="text" id="searchCallsPage" placeholder="Search calls" onInput={(e) => window.filterCallsPage?.(e.target.value)} />
          </div>
        </div>
        <div className="contacts-list" id="callsPageList" />
      </div>
    </div>
  );
}
